use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tv_core::{DetectOptions, Engine, EntityType, Session, SessionError};

use crate::copy::{self, Purpose, Texts};
use crate::rewrite::{restoring, tokens_restored, Findings, Plan};
use crate::{DocError, Excess, ExtractOptions, Format, Removed};

/// A copy of a document without its sensitive values.
#[derive(Clone)]
pub struct MaskedCopy {
    pub bytes: Vec<u8>,
    pub format: Format,
    /// What the copy does not have, to tell the user.
    pub removed: Vec<Removed>,
    /// Number of values replaced per category. A text that appears many times
    /// in the file counts once.
    pub counts: BTreeMap<EntityType, usize>,
    /// The copy as a text, to look at it before it goes anywhere.
    pub text: String,
    /// The tokens that the copy holds.
    pub tokens: BTreeSet<String>,
}

impl fmt::Debug for MaskedCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MaskedCopy")
            .field("bytes", &self.bytes.len())
            .field("removed", &self.removed)
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

/// A document with the values of a session, for the owner of the session.
#[derive(Clone)]
pub struct RestoredCopy {
    pub bytes: Vec<u8>,
    /// Formulas that would have sent values away.
    pub removed: Vec<Removed>,
    /// The tokens that were replaced by their value, at least once.
    pub restored: BTreeSet<String>,
    /// The tokens still in the document: the session does not know them, or
    /// they are where no value is put back.
    pub left: BTreeSet<String>,
}

impl fmt::Debug for RestoredCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestoredCopy")
            .field("bytes", &self.bytes.len())
            .field("removed", &self.removed)
            .finish_non_exhaustive()
    }
}

/// A document to mask, whose texts were read. With [`ExtractOptions::worker`],
/// only the isolated reader opens the file.
///
/// The steps are apart so that the slow ones stay out of a session store
/// update, and so that a server can give each one its own turn:
///
/// 1. [`Draft::read`] reads the file;
/// 2. [`Draft::detect`] runs the engine;
/// 3. [`Redaction::mask`] takes the tokens from the session. It is fast and
///    can run again: call it inside [`tv_core::SessionStore::update`];
/// 4. [`Redaction::finish`] writes the copy and checks it.
pub struct Draft {
    /// Its extension is enough: the name can be sensitive.
    name: String,
    bytes: Vec<u8>,
    format: Format,
    options: ExtractOptions,
    texts: Texts,
}

/// A document whose sensitive values are known: see [`Draft`].
pub struct Redaction {
    name: String,
    bytes: Vec<u8>,
    format: Format,
    options: ExtractOptions,
    findings: Findings,
}

impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draft").finish_non_exhaustive()
    }
}

impl fmt::Debug for Redaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Redaction").finish_non_exhaustive()
    }
}

fn neutral(name: &str) -> String {
    format!("file.{}", name.rsplit('.').next().unwrap_or_default())
}

impl Draft {
    /// `name` is only used for its extension. It can itself be sensitive: the
    /// caller gives the copy its name.
    pub fn read(name: &str, bytes: Vec<u8>, options: ExtractOptions) -> Result<Self, DocError> {
        let format = Format::of(name)?;
        if !format.can_be_rewritten() {
            return Err(DocError::ReadOnly);
        }
        let name = neutral(name);
        let texts = copy::texts(&name, &bytes, Purpose::Mask, &options)?;
        Ok(Self {
            name,
            bytes,
            format,
            options,
            texts,
        })
    }

    /// Bytes of the texts that [`Self::detect`] reads, to weigh its cost.
    pub fn text_bytes(&self) -> usize {
        self.texts.texts.iter().map(|text| text.text.len()).sum()
    }

    pub fn detect(
        self,
        engine: &dyn Engine,
        detection: &DetectOptions,
    ) -> Result<Redaction, DocError> {
        Ok(Redaction {
            name: self.name,
            bytes: self.bytes,
            format: self.format,
            options: self.options,
            findings: Findings::detect(self.texts, engine, detection)?,
        })
    }
}

impl Redaction {
    pub fn mask(&self, session: &mut Session) -> Result<Plan, SessionError> {
        self.findings.mask(session)
    }

    /// Fails rather than return a copy that still holds a known value.
    pub fn finish(self, plan: &Plan) -> Result<MaskedCopy, DocError> {
        let edits = plan.edits();
        let written = copy::write(&self.name, &self.bytes, Purpose::Mask, edits, &self.options)?;
        if let Some(place) = plan.leftover(&written.texts)? {
            return Err(DocError::Leftover(place));
        }
        // Not those of a text that was dropped.
        let mut tokens = copy::all_tokens(&written.texts);
        tokens.retain(|token| plan.gives(token));
        Ok(MaskedCopy {
            bytes: written.bytes,
            format: self.format,
            removed: written.removed,
            counts: plan.counts().clone(),
            text: written.preview,
            tokens,
        })
    }
}

/// [`Draft`] in one call, for a session that is not shared.
pub fn redact(
    name: &str,
    bytes: &[u8],
    options: &ExtractOptions,
    session: &mut Session,
    engine: &dyn Engine,
    detection: &DetectOptions,
) -> Result<MaskedCopy, DocError> {
    let draft = Draft::read(name, bytes.to_vec(), options.clone())?;
    let redaction = draft.detect(engine, detection)?;
    let plan = redaction.mask(session).map_err(|error| match error {
        SessionError::Full => DocError::Limit(Excess::Values),
        _ => DocError::Detection,
    })?;
    redaction.finish(&plan)
}

/// Puts the values of `session` back in a document, usually a copy made by
/// [`redact`] that was worked on since. The result is for the owner of the
/// session.
///
/// Whoever worked on the copy can have written anything in it. No value goes
/// in the address of something that an office suite fetches by itself, and the
/// formulas that ask another machine are dropped.
pub fn restore(
    name: &str,
    bytes: &[u8],
    options: &ExtractOptions,
    session: &Session,
) -> Result<RestoredCopy, DocError> {
    if !Format::of(name)?.can_be_rewritten() {
        return Err(DocError::ReadOnly);
    }
    let name = neutral(name);
    let before = copy::texts(&name, bytes, Purpose::Restore, options)?;
    let edits = restoring(session, &before.texts);
    let written = copy::write(&name, bytes, Purpose::Restore, edits, options)?;
    // A value that looks like a token was not one when the file came.
    let mut left = copy::all_tokens(&written.texts);
    left.retain({
        let before = copy::all_tokens(&before);
        move |token| before.contains(token)
    });
    Ok(RestoredCopy {
        bytes: written.bytes,
        removed: written.removed,
        restored: tokens_restored(session, &before.texts),
        left,
    })
}
