use std::time::{Duration, Instant};

use crate::{DocError, Excess};

/// What a file may cost. A file over a limit is refused, never cut.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    /// Size of the file itself, in bytes.
    pub file_bytes: usize,
    /// Size of all the parts of an Office file once unpacked.
    pub unpacked_bytes: u64,
    /// Entries in an Office file.
    pub entries: usize,
    /// Elements, attributes and texts in the XML of one Office file. Each
    /// takes about 100 bytes of memory, a spreadsheet cell counts for six.
    pub xml_nodes: usize,
    pub xml_depth: usize,
    /// Characters of text taken out of one document.
    pub text_bytes: usize,
    pub pages: usize,
    /// Pages that need text recognition, which takes seconds for each.
    pub ocr_pages: usize,
    /// Pixels of an image file.
    pub image_pixels: u64,
    /// Time for one document, text recognition included.
    pub time: Duration,
    /// Address space of the isolated reader. Unix only.
    pub worker_memory: u64,
}

impl Default for Limits {
    fn default() -> Self {
        const MIB: usize = 1024 * 1024;
        Self {
            file_bytes: 20 * MIB,
            unpacked_bytes: 200 * MIB as u64,
            entries: 5_000,
            xml_nodes: 6_000_000,
            xml_depth: 200,
            text_bytes: 20 * MIB,
            pages: 1_000,
            ocr_pages: 30,
            image_pixels: 50_000_000,
            time: Duration::from_secs(180),
            worker_memory: 2048 * MIB as u64,
        }
    }
}

impl Limits {
    pub(crate) fn check_size(&self, bytes: &[u8]) -> Result<(), DocError> {
        if bytes.len() > self.file_bytes {
            return Err(DocError::TooLarge {
                max_mib: self.file_bytes / (1024 * 1024),
            });
        }
        Ok(())
    }

    pub(crate) fn check_text(&self, bytes: usize) -> Result<(), DocError> {
        if bytes > self.text_bytes {
            return Err(DocError::Limit(Excess::Text));
        }
        Ok(())
    }

    pub(crate) fn deadline(&self) -> Deadline {
        Deadline(Instant::now() + self.time)
    }
}

/// The moment after which work on a document stops.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Deadline(Instant);

impl Deadline {
    pub fn check(self) -> Result<(), DocError> {
        if self.is_over() {
            return Err(DocError::Limit(Excess::Time));
        }
        Ok(())
    }

    pub fn is_over(self) -> bool {
        Instant::now() >= self.0
    }
}
