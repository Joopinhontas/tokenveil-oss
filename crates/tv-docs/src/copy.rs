//! The two looks at a file that a copy needs. Both can happen in the isolated
//! reader: they know the texts of the file and what to write in their place,
//! and neither the engine nor the session.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::document::extract_here;
use crate::ooxml::package::Keep;
use crate::ooxml::OfficeFile;
use crate::rewrite::{Collector, Edit, Text, Writer};
use crate::text::TextFile;
use crate::worker::Task;
use crate::{DocError, ExtractOptions, Fault, Format, Limits, Place, Removed};

/// Which copy is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Purpose {
    /// What cannot be searched is left out.
    Mask,
    /// Nothing is left out, but what would send the values away.
    Restore,
    /// No copy is made: a masked one is read as it is.
    Check,
}

/// What is in a file.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Texts {
    /// Every text that can be rewritten, once each, always in the same order.
    pub texts: Vec<Text>,
    /// What was not offered as a text.
    pub others: Vec<Other>,
}

/// A name or a setting of the file, or a part of a text.
#[derive(PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub(crate) struct Other {
    pub place: Place,
    pub text: String,
    /// The engine saw it, inside a whole text.
    pub is_part: bool,
}

/// The new texts, by their number in [`Texts::texts`].
pub(crate) type Edits = Vec<(usize, Vec<Edit>)>;

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Written {
    /// Travels beside the rest, as it is.
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub removed: Vec<Removed>,
    /// The file as it is now, read again.
    pub texts: Texts,
    /// A masked copy as people see it. Empty for a restored one.
    pub preview: String,
}

enum File {
    Text(TextFile),
    Office(OfficeFile),
}

impl File {
    fn read(name: &str, bytes: &[u8], purpose: Purpose, limits: &Limits) -> Result<Self, DocError> {
        let format = Format::of(name)?;
        limits.check_size(bytes)?;
        Ok(match format {
            Format::Text | Format::Csv | Format::Json => {
                Self::Text(TextFile::read(bytes, format == Format::Json)?)
            }
            Format::Docx | Format::Xlsx | Format::Pptx => {
                let keep = match purpose {
                    Purpose::Mask => Keep::Searchable,
                    Purpose::Restore | Purpose::Check => Keep::Everything,
                };
                let mut file = OfficeFile::read(bytes, format, keep, limits, limits.deadline())?;
                if purpose == Purpose::Mask {
                    file.clean();
                }
                Self::Office(file)
            }
            Format::Pdf | Format::Png | Format::Jpeg => return Err(DocError::ReadOnly),
        })
    }

    fn texts(&mut self, purpose: Purpose, limits: &Limits) -> Result<Texts, DocError> {
        let mut collector = Collector::new(purpose);
        let others = match self {
            Self::Text(file) => {
                file.visit(&mut collector);
                Vec::new()
            }
            Self::Office(file) => {
                file.visit(&mut collector, limits.deadline())?;
                file.others(&collector, limits.deadline())?
            }
        };
        let others_bytes = others.iter().map(|other| other.text.len()).sum::<usize>();
        limits.check_text(collector.bytes() + others_bytes)?;
        Ok(Texts {
            texts: collector.into_texts(),
            others,
        })
    }
}

pub(crate) fn texts_here(
    name: &str,
    bytes: &[u8],
    purpose: Purpose,
    limits: &Limits,
) -> Result<Texts, DocError> {
    File::read(name, bytes, purpose, limits)?.texts(purpose, limits)
}

pub(crate) fn write_here(
    name: &str,
    bytes: &[u8],
    purpose: Purpose,
    edits: Edits,
    limits: &Limits,
) -> Result<Written, DocError> {
    let mut file = File::read(name, bytes, purpose, limits)?;
    let texts = file.texts(purpose, limits)?.texts;
    let mut writer = Writer::new(purpose, texts, edits)?;
    let (bytes, removed) = match file {
        File::Text(mut file) => {
            file.visit(&mut writer);
            (file.write(), Vec::new())
        }
        File::Office(mut file) => {
            file.visit(&mut writer, limits.deadline())?;
            (file.write()?, file.removed())
        }
    };
    if writer.unknown {
        return Err(DocError::Leftover(Place::Other));
    }
    // The limits were checked on the original. Tokens can be longer than the
    // values they replace.
    let limits = Limits {
        file_bytes: limits.file_bytes.saturating_mul(4),
        text_bytes: limits.text_bytes.saturating_mul(4),
        unpacked_bytes: limits.unpacked_bytes.saturating_mul(4),
        xml_nodes: limits.xml_nodes.saturating_mul(2),
        ..limits.clone()
    };
    let texts = texts_here(name, &bytes, Purpose::Check, &limits)?;
    let preview = match purpose {
        Purpose::Mask => {
            let options = ExtractOptions {
                limits,
                ..ExtractOptions::default()
            };
            match extract_here(name, &bytes, &options) {
                Ok(document) => document.text(),
                Err(DocError::Empty) => String::new(),
                Err(error) => return Err(error),
            }
        }
        Purpose::Restore | Purpose::Check => String::new(),
    };
    Ok(Written {
        bytes,
        removed,
        texts,
        preview,
    })
}

/// [`texts_here`], in the isolated reader when there is one.
pub(crate) fn texts(
    name: &str,
    bytes: &[u8],
    purpose: Purpose,
    options: &ExtractOptions,
) -> Result<Texts, DocError> {
    options.limits.check_size(bytes)?;
    let Some(worker) = &options.worker else {
        return texts_here(name, bytes, purpose, &options.limits);
    };
    let (texts, _) = worker.copy(name, bytes, options, Task::Texts(purpose))?;
    Ok(texts)
}

/// [`write_here`], in the isolated reader when there is one.
pub(crate) fn write(
    name: &str,
    bytes: &[u8],
    purpose: Purpose,
    edits: Edits,
    options: &ExtractOptions,
) -> Result<Written, DocError> {
    let Some(worker) = &options.worker else {
        return write_here(name, bytes, purpose, edits, &options.limits);
    };
    let task = Task::Write(purpose, edits);
    let (written, bytes): (Written, _) = worker.copy(name, bytes, options, task)?;
    if bytes.is_empty() {
        return Err(DocError::Worker(Fault::BadReply));
    }
    Ok(Written { bytes, ..written })
}

/// Tokens as `Session::anonymize` writes them.
pub(crate) fn tokens(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices('<') {
        let rest = &text[start + 1..];
        let Some(len) = rest.bytes().take(80).position(|b| b == b'>') else {
            continue;
        };
        let inner = &rest[..len];
        let valid = inner.rsplit_once('_').is_some_and(|(name, number)| {
            name.starts_with(|c: char| c.is_ascii_uppercase())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
        });
        if valid {
            found.push(start..start + len + 2);
        }
    }
    found
}

pub(crate) fn all_tokens(texts: &Texts) -> BTreeSet<String> {
    let others = texts.others.iter().map(|other| other.text.as_str());
    let all = texts.texts.iter().map(|t| t.text.as_str()).chain(others);
    all.flat_map(|text| tokens(text).into_iter().map(|token| &text[token]))
        .map(str::to_owned)
        .collect()
}
