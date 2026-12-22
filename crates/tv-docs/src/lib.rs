//! Reads documents and writes masked copies of them.
//!
//! - [`extract`] gives the text of a file, with text recognition for scans.
//! - [`redact`] writes a copy of a text, Word, Excel or PowerPoint file where
//!   sensitive values are replaced by the tokens of a session. What cannot be
//!   searched is left out of the copy, and the copy is read again before it is
//!   returned.
//! - [`restore`] puts the values back in such a copy.
//!
//! Files are hostile until proven otherwise: see [`Limits`] and [`Worker`].
//! All calls block and can take seconds: from async code, use
//! `spawn_blocking`.
//!
//! ```
//! # fn example(engine: &dyn tv_core::Engine) -> Result<(), tv_docs::DocError> {
//! use tv_core::{DetectOptions, Session};
//! use tv_docs::{extract, redact, restore, ExtractOptions};
//!
//! let document = extract("notes.txt", b"Hello", &ExtractOptions::default())?;
//! assert_eq!(document.text(), "Hello");
//!
//! // A server gives a worker here, for copies too.
//! let (mut session, reader) = (Session::new(), ExtractOptions::default());
//! let options = DetectOptions::default();
//! let copy = redact("notes.txt", b"Hello", &reader, &mut session, engine, &options)?;
//! let original = restore("notes.txt", &copy.bytes, &reader, &session)?.bytes;
//! # Ok(())
//! # }
//! ```

mod copy;
mod document;
mod error;
mod isolation;
mod limits;
mod ocr;
mod ooxml;
mod pdf;
mod reason;
mod redaction;
mod removed;
mod rewrite;
mod text;
mod worker;
mod xml;

pub use document::{extract, Block, Document, ExtractOptions, Format, Note};
pub use error::DocError;
pub use isolation::Isolation;
pub use limits::Limits;
pub use ocr::Ocr;
pub use reason::{Damage, Excess, Fault, Place};
pub use redaction::{redact, restore, Draft, MaskedCopy, Redaction, RestoredCopy};
pub use removed::Removed;
pub use rewrite::Plan;
#[doc(hidden)]
pub use worker::run_worker_with;
pub use worker::{run_worker, Worker};
