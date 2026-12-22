//! Finds the sensitive values of a document and replaces them in place.
//!
//! A document offers its texts to an [`Editor`], always in the same order. The
//! first editor only collects them, all are then masked in one batch, and the
//! second editor applies the result. A third one restores values.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use tv_core::{
    Anonymized, DetectOptions, Detected, Engine, EntityType, Escape, Origin, RestorePolicy,
    Session, SessionError, Span,
};

use crate::copy::{tokens, Edits, Other, Purpose, Texts};
use crate::{DocError, Fault, Place};

/// How a text of the document is searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Search {
    /// Written for people: read by the engine.
    Detect,
    /// An identifier, such as a style or a bookmark: only values found
    /// elsewhere are looked for, because the engine would see names in it.
    Known,
    /// The name of an author: masked whole.
    Person,
    /// The name of a typeface: searched like [`Search::Known`], and replaced
    /// whole by [`NEUTRAL_FONT`] when it holds a value, so that the file still
    /// names a font that exists.
    Font,
}

/// What a font name that holds a value becomes, in every part that names it.
pub(crate) const NEUTRAL_FONT: &str = "Arial";

/// A fragment of a text that the file stores in several places.
pub(crate) enum Piece<'a> {
    Text(&'a mut String),
    /// A tab or a line break, stored as an element that cannot be edited.
    Gap(char),
}

pub(crate) trait Editor {
    /// Reads or rewrites one text. Returns whether it changed.
    fn edit(&mut self, search: Search, pieces: &mut [Piece<'_>]) -> bool;

    /// Whether a sensitive value covers a part of `text`, without editing it.
    fn touches(&mut self, search: Search, text: &str, parts: &[Range<usize>]) -> bool;

    /// Whether the document is being restored rather than masked.
    fn is_restoring(&self) -> bool {
        false
    }

    fn edit_one(&mut self, search: Search, text: &mut String) -> bool {
        self.edit(search, &mut [Piece::Text(text)])
    }

    /// Whether `text` as a whole holds a sensitive value.
    fn is_sensitive(&mut self, search: Search, text: &str) -> bool {
        let whole = 0..text.len();
        self.touches(search, text, std::slice::from_ref(&whole))
    }
}

pub(crate) fn joined(pieces: &[Piece<'_>]) -> String {
    let mut text = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(part) => text.push_str(part),
            Piece::Gap(c) => text.push(*c),
        }
    }
    text
}

/// A replacement in a text, as byte offsets.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Edit {
    range: Range<usize>,
    text: String,
}

/// Writes each replacement in the first fragment it covers, which keeps the
/// formatting of that fragment, and deletes the rest of the old value.
fn apply(pieces: &mut [Piece<'_>], edits: &[Edit]) {
    let mut starts = Vec::with_capacity(pieces.len());
    let mut at = 0;
    for piece in pieces.iter() {
        starts.push(at);
        at += match piece {
            Piece::Text(text) => text.len(),
            Piece::Gap(c) => c.len_utf8(),
        };
    }
    // From the end, so that the offsets still to come stay valid.
    for edit in edits.iter().rev() {
        let mut covered: Vec<(usize, Range<usize>)> = Vec::new();
        for (index, piece) in pieces.iter().enumerate() {
            if matches!(piece, Piece::Gap(_)) {
                continue;
            }
            let end = match pieces.get(index + 1) {
                Some(_) => starts[index + 1],
                None => at,
            };
            let from = edit.range.start.max(starts[index]);
            let to = edit.range.end.min(end);
            if from < to {
                covered.push((index, from - starts[index]..to - starts[index]));
            }
        }
        for (rank, (index, range)) in covered.into_iter().enumerate().rev() {
            if let Piece::Text(text) = &mut pieces[index] {
                text.replace_range(range, if rank == 0 { &edit.text } else { "" });
            }
        }
    }
}

fn restored(session: &Session, text: &str) -> String {
    session
        .restore(text, Escape::None, &RestorePolicy::everything())
        .text
}

/// The replacements that turn `original` into `masked`.
fn edits(original: &str, masked: &str, session: &Session) -> Vec<Edit> {
    let mut edits = Vec::new();
    let (mut from, mut at) = (0, 0);
    for token in tokens(masked) {
        let value = restored(session, &masked[token.clone()]);
        if value == masked[token.clone()] {
            continue;
        }
        let same = &masked[from..token.start];
        let start = at + same.len();
        let matches = original
            .get(at..)
            .and_then(|rest| rest.strip_prefix(same))
            .is_some_and(|rest| rest.starts_with(&value));
        if !matches {
            break;
        }
        at = start + value.len();
        from = token.end;
        edits.push(Edit {
            range: start..at,
            text: masked[token].to_owned(),
        });
    }
    if original.get(at..) == masked.get(from..) {
        return edits;
    }
    // Formatting is lost, the result is still right.
    vec![Edit {
        range: 0..original.len(),
        text: masked.to_owned(),
    }]
}

/// One distinct text of the document.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Text {
    pub text: String,
    detect: bool,
    person: bool,
    /// Whether its line breaks and tabs are elements of the file: a value is
    /// then masked line by line, so that each token has a place to go.
    has_gaps: bool,
}

/// Collects the texts of a document.
pub(crate) struct Collector {
    purpose: Purpose,
    texts: Vec<Text>,
    known: HashMap<String, usize>,
    bytes: usize,
}

impl Collector {
    pub fn new(purpose: Purpose) -> Self {
        Self {
            purpose,
            texts: Vec::new(),
            known: HashMap::new(),
            bytes: 0,
        }
    }

    fn add(&mut self, search: Search, text: String, has_gaps: bool) {
        if text.trim().is_empty() {
            return;
        }
        let index = match self.known.get(&text) {
            Some(index) => *index,
            None => {
                let index = self.texts.len();
                self.bytes += text.len();
                self.known.insert(text.clone(), index);
                self.texts.push(Text {
                    text,
                    detect: false,
                    person: false,
                    has_gaps: false,
                });
                index
            }
        };
        let known = &mut self.texts[index];
        known.detect |= search == Search::Detect;
        known.person |= search == Search::Person;
        known.has_gaps |= has_gaps;
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Whether the engine will read this text, or it is masked whole.
    pub fn has(&self, text: &str) -> bool {
        let text = self.known.get(text).map(|index| &self.texts[*index]);
        text.is_some_and(|text| text.detect || text.person)
    }

    pub fn into_texts(self) -> Vec<Text> {
        self.texts
    }
}

impl Editor for Collector {
    fn edit(&mut self, search: Search, pieces: &mut [Piece<'_>]) -> bool {
        let has_gaps = pieces.iter().any(|p| matches!(p, Piece::Gap(_)));
        self.add(search, joined(pieces), has_gaps);
        false
    }

    fn touches(&mut self, search: Search, text: &str, _: &[Range<usize>]) -> bool {
        self.add(search, text.to_owned(), false);
        false
    }

    fn is_restoring(&self) -> bool {
        self.purpose == Purpose::Restore
    }
}

/// The texts of a document with what the engine found in them.
pub(crate) struct Findings {
    texts: Vec<(String, Vec<Span>)>,
    options: DetectOptions,
}

/// The copy would keep what is written in `others`, whose place is not for
/// words: a value there stops everything. Only what a person could have
/// written counts, with a space or an address: the rest is the vocabulary of
/// office suites, where the engine sees keys and numbers.
fn look_around(
    others: &[Other],
    engine: &dyn Engine,
    options: &DetectOptions,
) -> Result<(), DocError> {
    let is_written = |text: &str| {
        text.contains([' ', '\u{a0}', '@'])
            && text.chars().any(char::is_alphabetic)
            // A list of settings: `width:170pt; height:56pt`.
            && !(text.contains(':') && text.contains(';'))
    };
    let mut whole = String::new();
    let mut places = Vec::new();
    let others = others.iter().filter(|other| !other.is_part);
    for other in others.filter(|other| is_written(&other.text)) {
        whole.push_str(&other.text);
        places.push((whole.len(), other.place));
        whole.push('\n');
    }
    let spans = search(&whole, engine, options)?;
    match spans.iter().min_by_key(|span| span.start) {
        Some(span) => {
            let at = places.partition_point(|(end, _)| *end <= span.start);
            let place = places.get(at).map_or(Place::Other, |(_, place)| *place);
            Err(DocError::Leftover(place))
        }
        None => Ok(()),
    }
}

/// What the engine finds in `text`, escaped or not.
fn search(text: &str, engine: &dyn Engine, options: &DetectOptions) -> Result<Vec<Span>, DocError> {
    let found = Detected::detect(engine, text, options).map_err(|_| DocError::Detection)?;
    Ok(found.spans)
}

impl Findings {
    /// The engine reads all the texts as one, so that a cell or a heading
    /// gets the context it needs, and runs once.
    pub fn detect(
        collected: Texts,
        engine: &dyn Engine,
        options: &DetectOptions,
    ) -> Result<Self, DocError> {
        look_around(&collected.others, engine, options)?;
        let mut whole = String::new();
        let mut places: Vec<(Range<usize>, usize)> = Vec::new();
        for (index, text) in collected.texts.iter().enumerate() {
            if text.detect {
                let start = whole.len();
                whole.push_str(&text.text);
                places.push((start..whole.len(), index));
                whole.push('\n');
            }
        }
        let spans = search(&whole, engine, options)?;

        let mut texts: Vec<(String, Vec<Span>)> = Vec::with_capacity(collected.texts.len());
        for text in &collected.texts {
            let mut spans = Vec::new();
            if text.person {
                spans.push(Span {
                    start: 0,
                    end: text.text.len(),
                    entity: EntityType::new("PERSON").map_err(|_| DocError::Detection)?,
                    // Masked here, not searched for: an author is often
                    // called "User" or "Admin".
                    score: Span::SWEEP_MIN_SCORE / 2.0,
                });
            }
            texts.push((text.text.clone(), spans));
        }
        for span in spans {
            if whole.get(span.start..span.end).is_none() {
                return Err(DocError::Detection);
            }
            let first = places.partition_point(|(place, _)| place.end <= span.start);
            for (place, index) in &places[first..] {
                if place.start >= span.end {
                    break;
                }
                let start = span.start.max(place.start) - place.start;
                let end = span.end.min(place.end) - place.start;
                let text = &collected.texts[*index];
                let found = &mut texts[*index].1;
                for part in parts(&text.text, start..end, text.has_gaps) {
                    found.push(Span {
                        start: part.start,
                        end: part.end,
                        ..span.clone()
                    });
                }
            }
        }
        Ok(Self {
            texts,
            options: options.clone(),
        })
    }

    /// Masks every text with the tokens of `session`. Fast, and the same for
    /// the same session: it can run again inside a store update.
    pub fn mask(&self, session: &mut Session) -> Result<Plan, SessionError> {
        let batch: Vec<Detected<'_>> = self
            .texts
            .iter()
            .map(|(text, spans)| Detected {
                text,
                spans: spans.clone(),
            })
            .collect();
        let masked = session.anonymize(&batch, &self.options)?;
        let mut counts = BTreeMap::new();
        let mut all = Vec::new();
        for (index, ((text, _), masked)) in self.texts.iter().zip(&masked).enumerate() {
            let Anonymized {
                text: new,
                counts: n,
            } = masked;
            for (entity, n) in n {
                *counts.entry(entity.clone()).or_insert(0) += n;
            }
            if text != new {
                all.push((index, edits(text, new, session)));
            }
        }
        Ok(Plan {
            edits: all,
            counts,
            session: session.clone(),
            options: self.options.clone(),
        })
    }
}

/// `range` without the spaces around it, cut at line breaks and tabs when the
/// text has gaps.
fn parts(text: &str, range: Range<usize>, has_gaps: bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = range.start;
    let lines = text[range].split_inclusive(|c| has_gaps && matches!(c, '\n' | '\t'));
    for line in lines {
        let start = at + (line.len() - line.trim_start().len());
        let end = start + line.trim().len();
        if start < end {
            found.push(start..end);
        }
        at += line.len();
    }
    found
}

/// What to replace in a document. Holds real values: keep it in memory only.
pub struct Plan {
    edits: Edits,
    counts: BTreeMap<EntityType, usize>,
    session: Session,
    options: DetectOptions,
}

impl std::fmt::Debug for Plan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plan")
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

impl Plan {
    /// Number of replaced texts per category. A text that appears many times
    /// in the file counts once.
    pub fn counts(&self) -> &BTreeMap<EntityType, usize> {
        &self.counts
    }

    pub(crate) fn edits(&self) -> Edits {
        self.edits.clone()
    }

    /// Whether `token` stands for a value in this copy.
    pub(crate) fn gives(&self, token: &str) -> bool {
        let mut edits = self.edits.iter().flat_map(|(_, edits)| edits);
        edits.any(|edit| edit.text.contains(token))
    }

    /// Where a value of the session is still written, by the same search that
    /// masks them.
    pub(crate) fn leftover(&self, copy: &Texts) -> Result<Option<Place>, DocError> {
        let texts = copy.texts.iter().map(|t| (Place::Text, t.text.as_str()));
        let others = copy.others.iter().map(|o| (o.place, o.text.as_str()));
        let (places, batch): (Vec<Place>, Vec<(Origin, Detected<'_>)>) = texts
            .chain(others)
            .map(|(place, text)| {
                let spans = Vec::new();
                (place, (Origin::Model, Detected { text, spans }))
            })
            .unzip();
        let masked = self
            .session
            .clone()
            .anonymize_with_origins(&batch, &self.options)
            .map_err(|_| DocError::Detection)?;
        let mut all = places.iter().zip(masked.iter().zip(&batch));
        let left = all.find(|(_, (masked, (_, original)))| masked.text != original.text);
        Ok(left.map(|(place, _)| *place))
    }
}

/// Puts the values of `session` back.
pub(crate) fn restoring(session: &Session, texts: &[Text]) -> Edits {
    let edits = texts.iter().enumerate().map(|(index, text)| {
        let mut edits = Vec::new();
        let mut at = 0;
        // No token goes over a line, and a line break of the file is not
        // always a character that can be replaced.
        for line in text.text.split_inclusive(['\n', '\t']) {
            edits.extend(restoring_line(session, line).into_iter().map(|edit| Edit {
                range: edit.range.start + at..edit.range.end + at,
                ..edit
            }));
            at += line.len();
        }
        (index, edits)
    });
    edits.filter(|(_, edits)| !edits.is_empty()).collect()
}

/// The tokens of `texts` that stand for a value of `session`, however they are
/// written, and that [`restoring`] replaces.
pub(crate) fn tokens_restored(session: &Session, texts: &[Text]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in texts.iter().flat_map(|text| text.text.lines()) {
        let wanted = restored(session, line);
        if wanted != line {
            let left = token_names(&wanted);
            let gone = token_names(line).into_iter().filter(|n| !left.contains(n));
            found.extend(gone.map(|name| format!("<{name}>")));
        }
    }
    found
}

/// `PERSON_1` in `<PERSON_1>`, `&lt;person\_1&gt;` and `PERSON_1`.
fn token_names(line: &str) -> BTreeSet<String> {
    let plain = line.to_ascii_uppercase().replace("\\U003C", "<");
    let plain = plain.replace('\\', "");
    let words = plain.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    words
        .filter(|word| {
            word.rsplit_once('_').is_some_and(|(name, number)| {
                name.starts_with(|c: char| c.is_ascii_uppercase())
                    && !number.is_empty()
                    && number.bytes().all(|b| b.is_ascii_digit())
            })
        })
        .map(str::to_owned)
        .collect()
}

fn restoring_line(session: &Session, line: &str) -> Vec<Edit> {
    let wanted = restored(session, line);
    if wanted == line {
        return Vec::new();
    }
    let edits: Vec<Edit> = tokens(line)
        .into_iter()
        .map(|range| Edit {
            text: restored(session, &line[range.clone()]),
            range,
        })
        .collect();
    let mut result = line.to_owned();
    apply(&mut [Piece::Text(&mut result)], &edits);
    if result == wanted {
        return edits;
    }
    // A token was altered, for example its case: what differs is replaced as
    // one.
    let same = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
        let pairs = pairs.take_while(|(a, b)| a == b);
        pairs.map(|(a, _)| a.len_utf8()).sum()
    };
    let start = same(&mut line.chars().zip(wanted.chars()));
    let (left, new) = (&line[start..], &wanted[start..]);
    let end = same(&mut left.chars().rev().zip(new.chars().rev()));
    vec![Edit {
        range: start..line.len() - end,
        text: new[..new.len() - end].to_owned(),
    }]
}

/// Applies edits to the document whose texts they are for.
pub(crate) struct Writer {
    purpose: Purpose,
    edits: HashMap<String, Vec<Edit>>,
    /// A text was met that the collector did not see.
    pub unknown: bool,
}

impl Writer {
    pub fn new(purpose: Purpose, texts: Vec<Text>, edits: Edits) -> Result<Self, DocError> {
        let mut all: Vec<(String, Vec<Edit>)> = texts
            .into_iter()
            .map(|text| (text.text, Vec::new()))
            .collect();
        for (index, edits) in edits {
            all.get_mut(index)
                .ok_or(DocError::Worker(Fault::BadReply))?
                .1 = edits;
        }
        Ok(Self {
            purpose,
            edits: all.into_iter().collect(),
            unknown: false,
        })
    }

    fn edits(&mut self, text: &str) -> &[Edit] {
        match self.edits.get(text) {
            Some(edits) => edits,
            None => {
                self.unknown |= !text.trim().is_empty();
                &[]
            }
        }
    }
}

impl Editor for Writer {
    fn edit(&mut self, search: Search, pieces: &mut [Piece<'_>]) -> bool {
        let edits = self.edits(&joined(pieces));
        if edits.is_empty() {
            return false;
        }
        if search == Search::Font {
            // A token is not a font: the same neutral one everywhere.
            let mut texts = pieces.iter_mut().filter_map(|piece| match piece {
                Piece::Text(text) => Some(text),
                Piece::Gap(_) => None,
            });
            if let Some(first) = texts.next() {
                NEUTRAL_FONT.clone_into(first);
            }
            texts.for_each(|text| text.clear());
            return true;
        }
        apply(pieces, edits);
        true
    }

    fn touches(&mut self, _: Search, text: &str, parts: &[Range<usize>]) -> bool {
        if self.is_restoring() {
            return false;
        }
        self.edits(text).iter().any(|edit| {
            parts
                .iter()
                .any(|part| part.start < edit.range.end && edit.range.start < part.end)
        })
    }

    fn is_restoring(&self) -> bool {
        self.purpose == Purpose::Restore
    }
}
