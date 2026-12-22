use crate::terms::CustomTerms;
use crate::variant::{Decoding, View};
use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Entity category, for example `PERSON`. Uppercase ASCII letters, digits and
/// underscores, because it becomes the visible part of a token.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EntityType(String);

impl EntityType {
    pub fn new(name: impl Into<String>) -> Result<Self, EngineError> {
        let name = name.into();
        let valid = name.len() <= 48
            && name.starts_with(|c: char| c.is_ascii_uppercase())
            && !name.ends_with('_')
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if valid {
            Ok(Self(name))
        } else {
            Err(EngineError::InvalidEntityType)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Categories whose values are natural words. The engine must use these
    /// names for people, places and organisations: their values are only
    /// searched for as whole words, where every other value is searched for
    /// anywhere.
    pub const NATURAL_WORDS: [&'static str; 3] = ["PERSON", "LOCATION", "ORGANIZATION"];

    pub fn is_natural_word(&self) -> bool {
        Self::NATURAL_WORDS.contains(&self.as_str())
    }

    /// Category of the tokens that stand for token-shaped text found in the
    /// input, such as a `<PERSON_1>` typed by the user. Not sensitive.
    pub fn literal() -> Self {
        Self("LITERAL".to_owned())
    }
}

impl TryFrom<String> for EntityType {
    type Error = EngineError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<EntityType> for String {
    fn from(value: EntityType) -> Self {
        value.0
    }
}

/// A sensitive range, as byte offsets into the analysed text.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub entity: EntityType,
    /// Confidence between 0 and 1. Names merged ranges, and decides whether
    /// the value is remembered: below [`Span::SWEEP_MIN_SCORE`] the range is
    /// masked where it was detected, but its value is not searched for in
    /// the rest of the session. Credentials are always remembered.
    pub score: f32,
}

impl Span {
    /// An engine gives a lower score to a doubtful detection, typically a
    /// common word tagged as a name by the model, so that one false positive
    /// does not mask that word in every file of a coding session.
    pub const SWEEP_MIN_SCORE: f32 = 0.5;

    /// From this score, a person, a place or an organisation is a name and
    /// nothing else: one word in lowercase, as in `castellane-prod`, is then
    /// the same name. `Rose` is not one of them. An engine can tell it of one
    /// word of a longer name, with a range of its own inside the other.
    pub const DISTINCT_SCORE: f32 = 0.99;
}

/// A text with its detected ranges, ready for [`crate::Session::anonymize`].
#[derive(Clone)]
pub struct Detected<'a> {
    pub text: &'a str,
    pub spans: Vec<Span>,
}

impl fmt::Debug for Detected<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Detected")
            .field("bytes", &self.text.len())
            .field("spans", &self.spans.len())
            .finish()
    }
}

impl<'a> Detected<'a> {
    /// Bytes read on each side of what was decoded.
    const REACH: usize = 800;

    /// Runs the engine on one text. Slow with a model: call it before taking
    /// any lock on the session, never inside [`crate::SessionStore::update`].
    ///
    /// A text that holds JSON, percent or HTML escapes is also shown to the
    /// engine decoded, once per kind of escape found in it: an address
    /// written `jean\u0040example.com` in nested JSON is not an address
    /// for the engine until it is decoded. What the engine finds there is
    /// mapped back to the bytes of the original text. A text without any
    /// escape costs one run of the engine, as before; with a few of them,
    /// only the lines around each one are read again.
    pub fn detect(
        engine: &dyn Engine,
        text: &'a str,
        options: &DetectOptions,
    ) -> Result<Self, EngineError> {
        let mut spans = engine.detect(text, options)?;
        for decoding in Decoding::ENCODED {
            let Some(view) = View::decoded(text, decoding) else {
                continue;
            };
            for passage in view.passages(Self::REACH) {
                // What was said before only comes before the first words.
                let found = match passage.start {
                    0 => engine.detect(&view.text[passage.clone()], options)?,
                    _ => engine.detect(&view.text[passage.clone()], &options.after(""))?,
                };
                for span in found {
                    let outside = || {
                        EngineError::Detection("a detected range is outside its text".to_owned())
                    };
                    let read = &view.text[passage.clone()];
                    if span.start >= span.end || read.get(span.start..span.end).is_none() {
                        return Err(outside());
                    }
                    let (from, to) = (passage.start + span.start, passage.start + span.end);
                    let (start, end) = view.range(from, to).ok_or_else(outside)?;
                    // The rest was already seen in the text as written.
                    if view.decoded_between(from, to - 1) {
                        spans.push(Span { start, end, ..span });
                    }
                }
            }
        }
        Ok(Self { text, spans })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Run every available language. The safe default.
    #[default]
    Auto,
    Fr,
    En,
}

#[derive(Debug, Clone)]
pub struct DetectOptions {
    pub language: Language,
    /// Categories an administrator switched off for the deployment. Starts
    /// with [`DetectOptions::off_by_default`].
    pub disabled: BTreeSet<EntityType>,
    /// Terms declared by the organisation, always sensitive. An engine skips
    /// those that start with a zero byte: the server keeps its regular
    /// expressions there and searches for them itself.
    pub custom_terms: CustomTerms,
    /// End of what was said just before the text, when it is known: "the
    /// password?" tells what the text that answers it holds. Read as context
    /// only: no span ever points into it, and the caller masks that turn on
    /// its own. Any cache of results must have it in its key, like the rest
    /// of the options. Set it with [`DetectOptions::after`].
    pub previous_turn: String,
}

impl Default for DetectOptions {
    fn default() -> Self {
        Self {
            language: Language::default(),
            disabled: Self::off_by_default(),
            custom_terms: CustomTerms::new(),
            previous_turn: String::new(),
        }
    }
}

impl DetectOptions {
    /// Amounts of money are left in clear unless an administrator asks for
    /// them: alone they identify nobody, and a question about an invoice makes
    /// no sense without them. Accounts, cards and references stay masked.
    pub fn off_by_default() -> BTreeSet<EntityType> {
        BTreeSet::from([EntityType("TRANSACTION_AMOUNT".to_owned())])
    }

    /// A question further from the end of a turn is rarely the one answered.
    const PREVIOUS_TURN: usize = 600;

    /// The same options for a text that follows `previous`.
    pub fn after(&self, previous: &str) -> Self {
        let mut start = previous.len().saturating_sub(Self::PREVIOUS_TURN);
        while !previous.is_char_boundary(start) {
            start += 1;
        }
        Self {
            previous_turn: previous[start..].to_owned(),
            ..self.clone()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("invalid entity type")]
    InvalidEntityType,
    #[error("detection model unavailable: {0}")]
    ModelUnavailable(String),
    #[error("detection failed: {0}")]
    Detection(String),
}

/// Detects sensitive ranges. Synchronous and CPU-bound: async callers must use
/// `spawn_blocking`. Error messages must never contain the analysed text.
pub trait Engine: Send + Sync {
    /// Identifies rules and model version, used as a cache key.
    fn version(&self) -> &str;

    fn detect(&self, text: &str, options: &DetectOptions) -> Result<Vec<Span>, EngineError>;
}
