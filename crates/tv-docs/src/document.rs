use std::collections::BTreeMap;

use image::{DynamicImage, GrayImage, ImageDecoder, ImageReader};

use crate::limits::Deadline;
use crate::ocr::{Ocr, OcrError, Recognizer};
use crate::ooxml::package::Keep;
use crate::ooxml::OfficeFile;
use crate::text::TextFile;
use crate::{pdf, Damage, DocError, Excess, Fault, Limits, Worker};

/// A file format, from the extension of the file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Text, logs, Markdown.
    Text,
    Csv,
    Json,
    Docx,
    Xlsx,
    Pptx,
    Pdf,
    Png,
    Jpeg,
}

impl Format {
    /// The extensions that [`Format::of`] knows.
    pub const EXTENSIONS: [&'static str; 16] = [
        "txt", "md", "markdown", "log", "csv", "tsv", "json", "jsonl", "ndjson", "docx", "xlsx",
        "pptx", "pdf", "png", "jpg", "jpeg",
    ];

    pub fn of(name: &str) -> Result<Self, DocError> {
        let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
        Ok(match extension.to_ascii_lowercase().as_str() {
            "txt" | "md" | "markdown" | "log" => Self::Text,
            "csv" | "tsv" => Self::Csv,
            "json" | "jsonl" | "ndjson" => Self::Json,
            "docx" => Self::Docx,
            "xlsx" => Self::Xlsx,
            "pptx" => Self::Pptx,
            "pdf" => Self::Pdf,
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            // The old formats share nothing with the new ones but their name.
            "doc" | "xls" | "ppt" => return Err(DocError::Protected),
            "docm" | "xlsm" | "pptm" | "dotm" | "xltm" | "potm" => return Err(DocError::Macros),
            _ => return Err(DocError::Unsupported),
        })
    }

    /// Whether [`crate::redact`] and [`crate::restore`] accept this format.
    pub fn can_be_rewritten(self) -> bool {
        !matches!(self, Self::Pdf | Self::Png | Self::Jpeg)
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Text => "text/plain",
            Self::Csv => "text/csv",
            Self::Json => "application/json",
            Self::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Self::Pptx => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            }
            Self::Pdf => "application/pdf",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

/// A piece of a document, for a preview that keeps its shape.
#[derive(Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    Heading {
        /// From 1 to 6.
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
    },
    Table {
        /// Name of the sheet, in a spreadsheet.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        rows: Vec<Vec<String>>,
    },
}

impl std::fmt::Debug for Block {
    // Holds real values: keep them out of logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::Heading { .. } => "Heading",
            Self::Paragraph { .. } => "Paragraph",
            Self::Table { .. } => "Table",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}

/// Something the user should know about the text of a document.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "note", rename_all = "snake_case")]
pub enum Note {
    /// The text of these pages was recognised from a picture: it may hold
    /// mistakes, and a misread value may escape detection.
    Recognised { pages: Vec<usize> },
    /// There are pictures beside the text, and what they show was not read.
    /// Without page numbers in an Office file.
    PicturesNotRead { pages: Vec<usize> },
    /// The address behind a link was not read, only the text it is under.
    /// Without page numbers in an Office file.
    LinksNotRead { pages: Vec<usize> },
    /// There are files, sounds or films inside, or links to other files that
    /// complete this one. `pages` is empty when they belong to no
    /// page.
    FilesNotRead { pages: Vec<usize> },
    /// Text deleted with tracked changes is still in the file.
    DeletionsNotRead,
    /// Some cells hold a formula without its last result.
    FormulasNotRead,
    /// A sheet, a slide, a drawing or the printed header of a sheet is
    /// missing from the text.
    PartsNotRead,
}

/// The content of a file, in reading order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Document {
    pub format: Format,
    pub blocks: Vec<Block>,
    pub notes: Vec<Note>,
}

impl Document {
    /// The whole text: one line for a paragraph or a table row, with ` | `
    /// between cells. An empty cell keeps its place, unless its whole column
    /// is empty.
    pub fn text(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for block in &self.blocks {
            match block {
                Block::Heading { text, .. } | Block::Paragraph { text } => {
                    lines.push(text.clone());
                }
                Block::Table { name, rows } => {
                    lines.extend(name.iter().map(|name| format!("--- {name} ---")));
                    lines.extend(table_lines(rows));
                }
            }
        }
        lines.join("\n")
    }

    /// Every text of the document, in a fixed order, to mask them in one
    /// batch and write them back.
    pub fn texts_mut(&mut self) -> Vec<&mut String> {
        let mut texts = Vec::new();
        for block in &mut self.blocks {
            match block {
                Block::Heading { text, .. } | Block::Paragraph { text } => texts.push(text),
                Block::Table { name, rows } => {
                    texts.extend(name.iter_mut().chain(rows.iter_mut().flatten()));
                }
            }
        }
        texts
    }
}

/// Takes a time proportional to the number of cells: rows of very different
/// lengths must not cost their product.
fn table_lines(rows: &[Vec<String>]) -> impl Iterator<Item = String> + '_ {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut used = vec![false; width];
    for row in rows {
        for (used, cell) in used.iter_mut().zip(row) {
            *used |= !cell.trim().is_empty();
        }
    }
    rows.iter().map(move |row| {
        let cells = row.iter().zip(&used).filter(|(_, used)| **used);
        let line = cells.map(|(cell, _)| cell.trim()).collect::<Vec<_>>();
        line.join(" | ").trim_end_matches([' ', '|']).to_owned()
    })
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ExtractOptions {
    pub limits: Limits,
    pub ocr: Ocr,
    /// Where to read the file. Without it the file is read in this process:
    /// a hostile PDF can then use more memory and time than the limits say.
    /// A server that takes files from its users needs one.
    pub worker: Option<Worker>,
}

/// Reads a file. `name` is only used for its extension.
pub fn extract(name: &str, bytes: &[u8], options: &ExtractOptions) -> Result<Document, DocError> {
    let format = Format::of(name)?;
    options.limits.check_size(bytes)?;
    let Some(worker) = &options.worker else {
        return extract_here(name, bytes, options);
    };
    // The name can be sensitive, its extension is enough.
    let extension = name.rsplit('.').next().unwrap_or_default();
    let document = worker.extract(&format!("file.{extension}"), bytes, options)?;
    if document.format == format {
        Ok(document)
    } else {
        Err(DocError::Worker(Fault::BadReply))
    }
}

/// [`extract`] in this process.
pub(crate) fn extract_here(
    name: &str,
    bytes: &[u8],
    options: &ExtractOptions,
) -> Result<Document, DocError> {
    let format = Format::of(name)?;
    let limits = &options.limits;
    limits.check_size(bytes)?;
    let deadline = limits.deadline();
    let mut notes = Vec::new();
    let blocks = match format {
        Format::Text | Format::Csv | Format::Json => {
            let text = TextFile::read(bytes, false)?.into_text();
            vec![Block::Paragraph { text }]
        }
        Format::Docx | Format::Xlsx | Format::Pptx => {
            let file = OfficeFile::read(bytes, format, Keep::Everything, limits, deadline)?;
            if file.has_pictures() {
                notes.push(Note::PicturesNotRead { pages: Vec::new() });
            }
            notes.extend(file.unread(deadline)?);
            file.blocks(deadline)?
        }
        Format::Pdf => read_pdf(bytes, options, deadline, &mut notes)?,
        Format::Png | Format::Jpeg => {
            let picture = open_picture(bytes, format, limits)?;
            let text = Recognizer::find(&options.ocr, deadline)
                .and_then(|ocr| ocr.read(&picture, None, deadline))
                .map_err(|error| error.on(Vec::new()))?;
            notes.push(Note::Recognised { pages: Vec::new() });
            vec![Block::Paragraph { text }]
        }
    };
    let mut document = Document {
        format,
        blocks,
        notes,
    };
    let texts = document.texts_mut();
    // Empty texts count: each one takes memory and a separator.
    limits.check_text(texts.iter().map(|text| text.len() + 3).sum())?;
    if texts.iter().all(|text| text.trim().is_empty()) {
        return Err(DocError::Empty);
    }
    Ok(document)
}

fn open_picture(bytes: &[u8], format: Format, limits: &Limits) -> Result<GrayImage, DocError> {
    let damaged = |_| DocError::Damaged(Damage::Picture);
    let format = match format {
        Format::Png => image::ImageFormat::Png,
        _ => image::ImageFormat::Jpeg,
    };
    let mut decoder = ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_decoder()
        .map_err(damaged)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > limits.image_pixels {
        return Err(DocError::Limit(Excess::Pixels));
    }
    // Phones store a portrait photo lying on its side.
    let orientation = decoder.orientation().map_err(damaged)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(damaged)?;
    picture.apply_orientation(orientation);
    Ok(on_white(&picture))
}

/// Greys of a picture laid on white paper: a transparent background would
/// turn black, often the colour of the text.
fn on_white(picture: &DynamicImage) -> GrayImage {
    let picture = picture.to_luma_alpha8();
    GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [grey, alpha] = picture.get_pixel(x, y).0;
        let (grey, alpha) = (u32::from(grey), u32::from(alpha));
        image::Luma([((grey * alpha + 255 * (255 - alpha)) / 255) as u8])
    })
}

fn read_pdf(
    bytes: &[u8],
    options: &ExtractOptions,
    deadline: Deadline,
    notes: &mut Vec<Note>,
) -> Result<Vec<Block>, DocError> {
    let limits = &options.limits;
    let pdf = pdf::Reader::open(bytes, limits)?;
    let pages = pdf.read(limits, deadline)?;
    let numbers = |keep: fn(&pdf::PageText) -> bool| -> Vec<usize> {
        let pages = pages.iter().enumerate();
        pages.filter(|(_, p)| keep(p)).map(|(i, _)| i + 1).collect()
    };
    let scanned = numbers(|page| page.needs_ocr);
    let pictured = numbers(|page| page.has_pictures && !page.needs_ocr);
    let linked = numbers(|page| page.has_links);
    let filled = numbers(|page| page.has_files);
    if scanned.len() > limits.ocr_pages {
        return Err(DocError::Limit(Excess::OcrPages));
    }
    let recognised = recognise(&pdf, &scanned, &options.ocr, deadline)?;
    let blocks = pages
        .into_iter()
        .enumerate()
        .map(|(index, page)| match recognised.get(&(index + 1)) {
            Some(text) => text.clone(),
            None => page.text,
        })
        .filter(|text| !text.trim().is_empty())
        .map(|text| Block::Paragraph { text })
        .collect();
    if !scanned.is_empty() {
        notes.push(Note::Recognised { pages: scanned });
    }
    if !pictured.is_empty() {
        notes.push(Note::PicturesNotRead { pages: pictured });
    }
    if !linked.is_empty() {
        notes.push(Note::LinksNotRead { pages: linked });
    }
    if !filled.is_empty() || pdf.has_files() {
        notes.push(Note::FilesNotRead { pages: filled });
    }
    Ok(blocks)
}

/// Text of the given pages, read from their picture.
fn recognise(
    pdf: &pdf::Reader,
    pages: &[usize],
    ocr: &Ocr,
    deadline: Deadline,
) -> Result<BTreeMap<usize, String>, DocError> {
    let mut texts = BTreeMap::new();
    if pages.is_empty() {
        return Ok(texts);
    }
    let ocr = Recognizer::find(ocr, deadline).map_err(|error| error.on(pages.to_vec()))?;
    // A few at a time: a rendered page takes tens of megabytes.
    for group in pages.chunks(ocr.jobs()) {
        let mut pictures = Vec::with_capacity(group.len());
        for page in group {
            deadline.check()?;
            pictures.push((*page, pdf.render(page - 1)?));
        }
        let read: Vec<(usize, Result<String, OcrError>)> = std::thread::scope(|scope| {
            let readers: Vec<_> = pictures
                .iter()
                .map(|(page, picture)| {
                    let ocr = &ocr;
                    let reader = scope.spawn(move || ocr.read(picture, Some(300), deadline));
                    (*page, reader)
                })
                .collect();
            readers
                .into_iter()
                .map(|(page, reader)| (page, reader.join().unwrap_or(Err(OcrError::Failed))))
                .collect()
        });
        for (page, text) in read {
            texts.insert(page, text.map_err(|error| error.on(vec![page]))?);
        }
    }
    Ok(texts)
}
