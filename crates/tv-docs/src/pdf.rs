//! Text of PDF pages. A page whose text cannot be trusted is rendered for text
//! recognition instead of being passed over.

use std::collections::HashSet;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use hayro::kurbo::{BezPath, Point, Rect, Shape as _, Vec2};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::{BfString, WritingMode};
use hayro_interpret::hayro_syntax::object::{Array, Dict, Name, String as PdfString};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::hayro_syntax::{LoadPdfError, Pdf};
use hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask, TransformExt,
};
use image::GrayImage;

use crate::limits::Deadline;
use crate::{Damage, DocError, Excess, Limits};

/// Fewer characters than this is a page number or a stamp, not a page of text.
const LITTLE_TEXT: usize = 40;
/// Part of the page covered by pictures from which they may hold text.
const VISIBLE_PICTURES: f64 = 0.05;
/// Text drawn as shapes, letter by letter, takes at least this many.
const MANY_SHAPES: usize = 100;
/// Bytes of text searched on one page for the comments it already shows.
const MAX_SEARCHED: usize = 1 << 30;
/// Annotations that carry a file.
const FILES: [&[u8]; 6] = [
    b"FileAttachment",
    b"Sound",
    b"Movie",
    b"Screen",
    b"RichMedia",
    b"3D",
];
const OCR_DPI: f32 = 300.0;
const MAX_RENDERED_PIXELS: f32 = 25_000_000.0;

pub(crate) struct PageText {
    pub text: String,
    /// The text is missing, too short for what is drawn, or unreadable.
    pub needs_ocr: bool,
    pub has_pictures: bool,
    /// Links to an address, which is not in the text.
    pub has_links: bool,
    /// Files attached to the page, sounds and films.
    pub has_files: bool,
}

pub(crate) struct Reader {
    pdf: Pdf,
}

/// Carried by the unwinding that stops the interpreter.
struct Stop(DocError);

/// Runs the PDF library. A bug it has on a hostile file must not take the
/// process down, and unwinding is the only way to stop it half-way.
fn guarded<T>(run: impl FnOnce() -> T) -> Result<T, DocError> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|cause| match cause.downcast::<Stop>() {
        Ok(stop) => stop.0,
        Err(_) => DocError::Damaged(Damage::PdfContent),
    })
}

impl Reader {
    pub fn open(bytes: &[u8], limits: &Limits) -> Result<Self, DocError> {
        let pdf = guarded(|| Pdf::new(bytes.to_vec()))?.map_err(|error| match error {
            LoadPdfError::Decryption(_) => DocError::Protected,
            LoadPdfError::Invalid => DocError::Damaged(Damage::Pdf),
        })?;
        let pages = guarded(|| pdf.pages().len())?;
        if pages == 0 {
            return Err(DocError::Damaged(Damage::NoPage));
        }
        if pages > limits.pages {
            return Err(DocError::Limit(Excess::Pages));
        }
        Ok(Self { pdf })
    }

    pub fn read(&self, limits: &Limits, deadline: Deadline) -> Result<Vec<PageText>, DocError> {
        guarded(|| {
            let cache = InterpreterCache::new();
            let mut left = limits.text_bytes;
            self.pdf
                .pages()
                .iter()
                .map(|page| {
                    let read = read_page(page, &cache, left, deadline)?;
                    left -= read.text.len().min(left);
                    Ok(read)
                })
                .collect()
        })?
    }

    /// Whether files are attached to the whole document.
    pub fn has_files(&self) -> bool {
        let find = || {
            let root: Dict<'_> = self.pdf.xref().get(self.pdf.xref().root_id())?;
            let names = root.get::<Dict<'_>>("Names")?;
            names.get::<Dict<'_>>("EmbeddedFiles")
        };
        // A file that cannot say is said to have some.
        guarded(|| find().is_some()).unwrap_or(true)
    }

    /// A page as a scanner would see it.
    pub fn render(&self, index: usize) -> Result<GrayImage, DocError> {
        guarded(|| {
            let page = &self.pdf.pages()[index];
            let (width, height) = page.render_dimensions();
            let wanted = OCR_DPI / 72.0;
            let most = (MAX_RENDERED_PIXELS / (width * height).max(1.0)).sqrt();
            let longest = f32::from(u16::MAX) / width.max(height).max(1.0);
            let scale = wanted.min(most).min(longest);
            let pixmap = hayro::render(
                page,
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let grey = pixmap.data().iter().map(|p| luma(p.r, p.g, p.b)).collect();
            GrayImage::from_raw(pixmap.width().into(), pixmap.height().into(), grey)
                .ok_or(DocError::Damaged(Damage::Render))
        })?
    }
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8
}

fn read_page<'a>(
    page: &Page<'a>,
    cache: &InterpreterCache<'a>,
    max_bytes: usize,
    deadline: Deadline,
) -> Result<PageText, DocError> {
    deadline.check()?;
    let (width, height) = page.render_dimensions();
    let (width, height) = (f64::from(width), f64::from(height));
    let mut reader = PageReader {
        glyphs: Vec::new(),
        clips: Vec::new(),
        unreadable: 0,
        shapes: 0,
        pictures: 0.0,
        bytes: 0,
        max_bytes,
        calls: 0,
        deadline,
    };
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, width, height),
        cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    interpret_page(page, &mut context, &mut reader);

    let mut text = lay_out(&reader.glyphs);
    let mut left = MAX_SEARCHED;
    let annotations = annotations(page, max_bytes, deadline)?;
    for note in annotations.texts {
        // Looking for each of many comments in a long text takes hours. The
        // price of not looking is only a comment written twice.
        let searched = left.checked_sub(text.len());
        left = searched.unwrap_or(0);
        if searched.is_none() || !text.contains(&note) {
            text.push('\n');
            text.push_str(&note);
        }
    }
    let readable = text.chars().filter(|c| c.is_alphanumeric()).count();
    let shown = reader.glyphs.len();
    let covered = reader.pictures / (width * height).max(1.0);
    let has_pictures = covered > VISIBLE_PICTURES;
    let garbled = reader.unreadable * 10 > shown;
    let missing = readable < LITTLE_TEXT && (has_pictures || reader.shapes >= MANY_SHAPES);
    Ok(PageText {
        text,
        needs_ocr: garbled || missing,
        has_pictures,
        has_links: annotations.links,
        has_files: annotations.files,
    })
}

/// What lies over a page.
#[derive(Default)]
struct Annotations {
    /// Comments and values of form fields, which may have no visible text of
    /// their own.
    texts: Vec<String>,
    links: bool,
    files: bool,
}

fn annotations(
    page: &Page<'_>,
    max_bytes: usize,
    deadline: Deadline,
) -> Result<Annotations, DocError> {
    let mut found = Annotations::default();
    let Some(annotations) = page.raw().get::<Array<'_>>("Annots") else {
        return Ok(found);
    };
    let mut known = HashSet::new();
    let mut left = max_bytes;
    for annotation in annotations.filter_iter::<Dict<'_>>() {
        // Any action but a jump inside the document: it may hold an address,
        // the name of a file or a program.
        let action = annotation.get::<Dict<'_>>("A");
        let action = action.and_then(|a| a.get::<Name<'_>>("S"));
        found.links |= action.is_some_and(|kind| &*kind != b"GoTo");
        let kind = annotation.get::<Name<'_>>("Subtype");
        found.files |= kind.is_some_and(|kind| FILES.contains(&&*kind));
        let parent = annotation.get::<Dict<'_>>("Parent");
        let values = [
            annotation.get::<PdfString<'_>>("Contents"),
            annotation.get::<PdfString<'_>>("V"),
            parent.and_then(|p| p.get::<PdfString<'_>>("V")),
        ];
        for value in values.into_iter().flatten() {
            let text = decode(value.as_bytes());
            if !text.trim().is_empty() && known.insert(text.clone()) {
                left = left
                    .checked_sub(text.len())
                    .ok_or(DocError::Limit(Excess::Text))?;
                found.texts.push(text);
            }
        }
        deadline.check()?;
    }
    Ok(found)
}

/// A text string: UTF-16 or UTF-8 with a mark, or else close to Latin-1.
fn decode(bytes: &[u8]) -> String {
    let (encoding, skipped) =
        encoding_rs::Encoding::for_bom(bytes).unwrap_or((encoding_rs::WINDOWS_1252, 0));
    let (text, _) = encoding.decode_without_bom_handling(&bytes[skipped..]);
    text.replace("\r\n", "\n").replace('\r', "\n")
}

struct PlacedGlyph {
    text: String,
    start: Point,
    end: Point,
    /// Reading direction, of length 1.
    direction: Vec2,
    /// Size of the font on the page.
    size: f64,
    /// What shows of it, `None` for the whole page.
    clip: Option<Rect>,
}

struct PageReader {
    glyphs: Vec<PlacedGlyph>,
    /// Each within the one before.
    clips: Vec<Rect>,
    /// Glyphs without a known character.
    unreadable: usize,
    shapes: usize,
    /// Surface covered by pictures. Overlaps count twice.
    pictures: f64,
    bytes: usize,
    max_bytes: usize,
    calls: usize,
    deadline: Deadline,
}

impl PageReader {
    fn tick(&mut self) {
        self.calls += 1;
        if self.calls.is_multiple_of(256) && self.deadline.is_over() {
            resume_unwind(Box::new(Stop(DocError::Limit(Excess::Time))));
        }
        if self.bytes > self.max_bytes {
            resume_unwind(Box::new(Stop(DocError::Limit(Excess::Text))));
        }
    }
}

impl<'a> Device<'a> for PageReader {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {
        self.shapes += 1;
        self.tick();
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        let clip = clip.path.bounding_box();
        let clip = self.clips.last().map_or(clip, |last| last.intersect(clip));
        self.clips.push(clip);
        self.tick();
    }

    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
        self.tick();
    }

    /// Invisible text counts: it is how scanners store what they recognised.
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let vertical = matches!(run.writing_mode(), WritingMode::Vertical);
        for glyph in run.glyphs() {
            self.tick();
            let (text, width) = match &**glyph {
                Glyph::Outline(glyph) => (glyph.as_unicode(), glyph.advance_width()),
                Glyph::Type3(glyph) => (glyph.as_unicode(), glyph.advance_width()),
            };
            let text = match text {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(text)) => text,
                None => String::new(),
            };
            let text = readable(&text);
            if text.is_empty() {
                self.unreadable += 1;
            }
            self.bytes += text.len().max(1);
            let place = props.transform * glyph.transform();
            let advance = if vertical {
                Point::new(0.0, -1000.0)
            } else {
                Point::new(1000.0, 0.0)
            };
            let start = place * Point::ZERO;
            let em = place * advance - start;
            let size = em.hypot();
            if !(size.is_finite() && size > 0.0) {
                continue;
            }
            let width = if vertical {
                1.0
            } else {
                f64::from(width.unwrap_or(500.0)) / 1000.0
            };
            self.glyphs.push(PlacedGlyph {
                text,
                start,
                end: start + em * width,
                direction: em / size,
                size,
                clip: self.clips.last().copied(),
            });
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.tick();
        // The transform goes from pixels to the page.
        let pixels = f64::from(image.width()) * f64::from(image.height());
        self.pictures += pixels * props.transform.determinant().abs();
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn pop_transparency_group(&mut self) {}
}

/// The text of one glyph with ligatures spelled out, empty when the font does
/// not say what the glyph means.
fn readable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\t' | '\n' | '\r' => out.push(' '),
            '\u{ad}' => out.push('-'),
            '\u{fffd}' | '\u{e000}'..='\u{f8ff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Whether two glyphs of one line belong to different texts: one is drawn where
/// the other cannot show, like the next cell of a table after a text cut at the
/// edge of its own, or the second goes back over the first.
fn changes_text(last: &PlacedGlyph, next: &PlacedGlyph) -> bool {
    const EDGE: f64 = 0.5;
    /// More than any kerning.
    const BACK: f64 = -0.4;
    let hides = |clip: Option<Rect>, glyph: &PlacedGlyph| {
        let middle = glyph.start.midpoint(glyph.end);
        clip.is_some_and(|clip| !clip.inflate(EDGE, EDGE).contains(middle))
    };
    let is_word = |glyph: &PlacedGlyph| glyph.text.chars().all(char::is_alphanumeric);
    let along = (next.start - last.end).dot(last.direction);
    (next.clip != last.clip && (hides(next.clip, last) || hides(last.clip, next)))
        || (along < BACK * last.size && is_word(last) && is_word(next))
}

/// Joins glyphs into lines, in the order of the file. A new line starts when
/// the baseline moves, and a gap becomes a space, or a tab when it is wide
/// enough to separate two columns.
fn lay_out(glyphs: &[PlacedGlyph]) -> String {
    let mut lines = Vec::new();
    let mut start = 0;
    for at in 1..=glyphs.len() {
        if at == glyphs.len() || starts_line(&glyphs[at - 1], &glyphs[at]) {
            let line = join(&glyphs[start..at]);
            if !line.trim().is_empty() {
                lines.push(line.trim_end().to_owned());
            }
            start = at;
        }
    }
    lines.join("\n")
}

fn starts_line(last: &PlacedGlyph, next: &PlacedGlyph) -> bool {
    let size = last.size.max(next.size);
    let shift = next.start - last.end;
    let aside = shift.cross(last.direction).abs();
    let along = shift.dot(last.direction);
    last.direction.dot(next.direction) < 0.95 || aside > size * 0.5 || along < -size
}

fn join(line: &[PlacedGlyph]) -> String {
    const SPACE: f64 = 0.15;
    const COLUMN: f64 = 2.0;
    let gaps: Vec<f64> = line
        .windows(2)
        .map(|pair| (pair[1].start - pair[0].end).dot(pair[0].direction) / pair[0].size)
        .collect();
    // In letter-spaced text every glyph is followed by a gap.
    let mut sorted = gaps.clone();
    sorted.sort_by(f64::total_cmp);
    let usual = match sorted.len() {
        0..=5 => 0.0,
        len => sorted[len / 2].max(0.0),
    };
    let mut text = String::new();
    for (index, glyph) in line.iter().enumerate() {
        let gap = index.checked_sub(1).map_or(0.0, |i| gaps[i]) - usual;
        let is_spaced = text.is_empty() || text.ends_with([' ', '\t']);
        let last = index.checked_sub(1).map(|i| &line[i]);
        let is_other = last.is_some_and(|last| changes_text(last, glyph));
        if gap > COLUMN || (is_other && !is_spaced) {
            text.push('\t');
        } else if gap > SPACE && !is_spaced && !glyph.text.starts_with(' ') {
            text.push(' ');
        }
        text.push_str(&glyph.text);
    }
    text
}
