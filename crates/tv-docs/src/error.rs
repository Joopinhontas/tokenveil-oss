use crate::reason::{Damage, Excess, Fault, Place};

/// Why a document could not be read or rewritten. Messages never contain
/// text of the document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize)]
#[serde(tag = "error", content = "detail", rename_all = "snake_case")]
pub enum DocError {
    #[error("this file format is not supported")]
    Unsupported,
    /// The format can be read, but not rewritten (PDF and images).
    #[error("a copy cannot be written in this file format")]
    ReadOnly,
    #[error("the file is larger than {max_mib} MiB")]
    TooLarge { max_mib: usize },
    /// A limit on pages, unpacked size, nesting, time or memory.
    #[error("the file exceeds a safety limit: {0}")]
    Limit(Excess),
    #[error("the file is protected by a password, or in the old Office format")]
    Protected,
    #[error("files with macros are not accepted")]
    Macros,
    #[error("the file is damaged: {0}")]
    Damaged(Damage),
    #[error("no text was found in the file")]
    Empty,
    /// Pages whose text can only be read from their picture.
    #[error("text recognition (tesseract) is not installed and is needed for {}", list(.pages))]
    OcrMissing { pages: Vec<usize> },
    #[error("text recognition failed on {}", list(.pages))]
    OcrFailed { pages: Vec<usize> },
    #[error("sensitive data detection failed")]
    Detection,
    /// The written copy still held a detected value. It was discarded.
    #[error("a sensitive value could not be removed from {0}: no copy was made")]
    Leftover(Place),
    /// The system does not confine the reader, and nobody allowed to go on
    /// without: see [`crate::Worker::unconfined`].
    #[error("the system does not isolate the reader of files, so no file is read")]
    NotIsolated,
    /// The isolated reader could not be started or stopped early.
    #[error("the file could not be read safely: {0}")]
    Worker(Fault),
}

/// `page 3`, `pages 1, 2 and 8`, or `the picture` for an image file.
fn list(pages: &[usize]) -> String {
    match pages {
        [] => "the picture".to_owned(),
        [one] => format!("page {one}"),
        [first @ .., last] => {
            let first: Vec<String> = first.iter().map(usize::to_string).collect();
            format!("pages {} and {last}", first.join(", "))
        }
    }
}
