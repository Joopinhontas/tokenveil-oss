//! Where and how real values are put back.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::EntityType;

/// How a restored value must be escaped for the place it is written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escape {
    None,
    /// The token sits inside a JSON string literal (tool-call arguments).
    Json,
}

impl Escape {
    pub(crate) fn write(self, value: &str, out: &mut String) {
        match self {
            Escape::None => out.push_str(value),
            Escape::Json => {
                let quoted = serde_json::Value::from(value).to_string();
                out.push_str(quoted.get(1..quoted.len() - 1).unwrap_or_default());
            }
        }
    }

    /// The first character of `rest` as its reader will see it, so after
    /// JSON decoding where that applies. `Some(None)` at the end of the
    /// text, `None` when more of the stream is needed to tell.
    pub(crate) fn first_char(self, rest: &str, finished: bool) -> Option<Option<char>> {
        let unknown = if finished { Some(None) } else { None };
        let Some(first) = rest.chars().next() else {
            return unknown;
        };
        if self == Escape::None || first != '\\' {
            return Some(Some(first));
        }
        match rest.as_bytes().get(1) {
            None => unknown,
            Some(b'u') => match unicode_escape(rest) {
                Some(Some(c)) => Some(Some(c)),
                Some(None) => Some(Some(char::REPLACEMENT_CHARACTER)),
                None => unknown,
            },
            // Every short escape stands for a quote, a slash or a control
            // character: none of them is part of a word.
            Some(_) => Some(Some(' ')),
        }
    }
}

/// Decodes `\uXXXX`, or a surrogate pair, at the start of `text`.
/// `Some(None)` when it is malformed, `None` when the text is too short.
fn unicode_escape(text: &str) -> Option<Option<char>> {
    let unit = |at: usize| -> Option<Option<u32>> {
        let escape = text.as_bytes().get(at..at + 6)?;
        let hex = std::str::from_utf8(&escape[2..]).ok();
        let value = hex.and_then(|hex| u32::from_str_radix(hex, 16).ok());
        Some(value.filter(|_| escape.starts_with(b"\\u")))
    };
    let Some(high) = unit(0)? else {
        return Some(None);
    };
    if !(0xD800..0xDC00).contains(&high) {
        return Some(char::from_u32(high));
    }
    let Some(low) = unit(6)? else {
        return Some(None);
    };
    let pair = (0xDC00..0xE000)
        .contains(&low)
        .then(|| 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00));
    Some(pair.and_then(char::from_u32))
}

/// Follows the output as it is written and knows its last character as the
/// reader will see it. In JSON, `\n` ends with a line break, not with `n`.
#[derive(Debug, Clone, Default)]
pub(crate) struct LastChar {
    last: Option<char>,
    /// An escape sequence that is not finished yet.
    pending: String,
}

impl LastChar {
    pub(crate) fn get(&self) -> Option<char> {
        self.last
    }

    pub(crate) fn feed(&mut self, escape: Escape, piece: &str) {
        if escape == Escape::None {
            self.last = piece.chars().next_back().or(self.last);
            return;
        }
        for c in piece.chars() {
            if self.pending.is_empty() && c != '\\' {
                self.last = Some(c);
                continue;
            }
            self.pending.push(c);
            if self.pending.len() < 2 {
                continue;
            }
            let decoded = if self.pending.as_bytes()[1] == b'u' {
                match unicode_escape(&self.pending) {
                    None if self.pending.len() < 12 => continue,
                    Some(Some(c)) => c,
                    _ => char::REPLACEMENT_CHARACTER,
                }
            } else {
                ' '
            };
            self.last = Some(decoded);
            self.pending.clear();
        }
    }
}

/// Which categories may be restored at one destination.
///
/// Restoration is a power given to whoever controls the model's output: a
/// tool call that contains `<API_SECRET_1>` runs with the real secret. Pick
/// the policy from where the text goes, not from what is convenient.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestorePolicy {
    withheld: BTreeSet<EntityType>,
}

impl RestorePolicy {
    /// Categories whose value alone gives access to something. The engine
    /// must use these names for credentials.
    pub const CREDENTIALS: [&'static str; 3] = ["API_SECRET", "PASSWORD", "PRIVATE_KEY"];

    /// Restores every category. For text shown to the owner of the session:
    /// chat replies, documents, stored history.
    pub fn everything() -> Self {
        Self::default()
    }

    /// The default for anything a machine acts on (tool-call arguments):
    /// every category except [`RestorePolicy::CREDENTIALS`]. A caller that
    /// knows a tool only touches local files may use
    /// [`RestorePolicy::everything`] for that tool.
    pub fn tool_input() -> Self {
        Self::withholding(
            Self::CREDENTIALS
                .iter()
                .filter_map(|name| EntityType::new(*name).ok()),
        )
    }

    /// Restores every category except the given ones.
    pub fn withholding(categories: impl IntoIterator<Item = EntityType>) -> Self {
        Self {
            withheld: categories.into_iter().collect(),
        }
    }

    pub fn allows(&self, entity: &EntityType) -> bool {
        !self.withheld.contains(entity)
    }
}

/// A restored text. Contains real values: never log it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Restored {
    pub text: String,
    /// Known tokens left in place because the policy withholds their
    /// category, per category. Safe to log and to show.
    pub withheld: BTreeMap<EntityType, usize>,
}

impl fmt::Debug for Restored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Restored")
            .field("bytes", &self.text.len())
            .field("withheld", &self.withheld)
            .finish()
    }
}
