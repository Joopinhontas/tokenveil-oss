//! Declarative rules: a pattern, an optional check, and its own examples.

use std::ops::Range;

use crate::pattern::Regex;

/// Named groups that can hold the sensitive part of a match, in order. The
/// whole match is the value when none of them takes part in it.
const VALUE_GROUPS: [&str; 3] = ["a", "b", "v"];

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "names and examples are read by the tests")
)]
pub(crate) struct Rule {
    /// Shown in test failures only.
    pub(crate) name: &'static str,
    pub(crate) entity: &'static str,
    pub(crate) pattern: &'static str,
    /// Rejects matches a pattern cannot rule out: checksums, context.
    pub(crate) check: fn(&Match) -> bool,
    /// Texts with the exact value the rule must find in them. `{w20}` stands
    /// for 20 generated characters, see [`crate::samples`]: a literal secret
    /// would be refused by secret scanners.
    pub(crate) finds: &'static [(&'static str, &'static str)],
    /// Texts in which the rule must find nothing.
    pub(crate) ignores: &'static [&'static str],
}

/// A candidate value with the text around it.
pub(crate) struct Match<'t> {
    pub(crate) text: &'t str,
    pub(crate) range: Range<usize>,
}

impl<'t> Match<'t> {
    pub(crate) fn value(&self) -> &'t str {
        &self.text[self.range.clone()]
    }

    /// Up to `bytes` of text on the left, cut at a character boundary.
    pub(crate) fn before(&self, bytes: usize) -> &'t str {
        let mut start = self.range.start.saturating_sub(bytes);
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        &self.text[start..self.range.start]
    }

    pub(crate) fn after(&self, bytes: usize) -> &'t str {
        let mut end = (self.range.end + bytes).min(self.text.len());
        while !self.text.is_char_boundary(end) {
            end -= 1;
        }
        &self.text[self.range.end..end]
    }

    /// Whether the value is a word of its own, not the inside of a longer one.
    pub(crate) fn is_whole(&self) -> bool {
        let part = |c: char| c.is_alphanumeric() || c == '_';
        !self.before(4).ends_with(part) && !self.after(4).starts_with(part)
    }

    /// Like [`Match::is_whole`], for numbers: `1.2` and `1,234` are one value.
    pub(crate) fn is_whole_number(&self) -> bool {
        let before = self.before(2).as_bytes();
        let after = self.after(2).as_bytes();
        // A long number next to a comma is a cell of a row: `7,45390998...`.
        let cell = |mark: u8| {
            let digits = self.value().bytes().filter(u8::is_ascii_digit).count();
            mark == b',' && digits >= 9 || matches!(mark, b':' | b'/') && digits >= 13
        };
        let continues_left = matches!(before, [b'0'..=b'9', b'.' | b',' | b'-' | b'/' | b':']);
        let continues_right = matches!(after, [b'.' | b',' | b'-' | b'/' | b':', b'0'..=b'9']);
        self.is_whole()
            && (!continues_left || cell(before[1]))
            && (!continues_right || cell(after[0]))
    }

    /// Whether one of `words` appears in the `bytes` before the value, on the
    /// same line or the one above. `words` are lowercase.
    pub(crate) fn preceded_by(&self, bytes: usize, words: &[&str]) -> bool {
        let context = self.before(bytes).to_lowercase();
        words.iter().any(|word| contains_word(&context, word))
    }
}

/// Whether `word` is in `text` without letters glued to it.
pub(crate) fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text[..at].ends_with(char::is_alphabetic)
            && !text[at + word.len()..].starts_with(char::is_alphabetic)
    })
}

/// No further check.
pub(crate) fn any(_: &Match) -> bool {
    true
}

pub(crate) fn whole(m: &Match) -> bool {
    m.is_whole()
}

pub(crate) struct Compiled {
    pub(crate) rule: &'static Rule,
    regex: Regex,
    groups: Vec<usize>,
}

impl Compiled {
    pub(crate) fn new(rule: &'static Rule) -> Result<Self, crate::pattern::Error> {
        let regex = Regex::new(rule.pattern)?;
        let groups = VALUE_GROUPS
            .iter()
            .filter_map(|name| regex.group(name))
            .collect();
        Ok(Self {
            rule,
            regex,
            groups,
        })
    }

    /// Ranges of the values found in `text`.
    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>)) {
        let mut at = 0;
        while let Some(m) = self.regex.find_at(text, at) {
            let range = if self.groups.is_empty() {
                Some(m.range())
            } else {
                self.regex.captures_at(text, m.start()).map(|c| {
                    let group = self.groups.iter().find_map(|group| c.get(*group));
                    group.map_or(m.range(), |group| group.range())
                })
            };
            let accepted = range.filter(|range| {
                !range.is_empty()
                    && (self.rule.check)(&Match {
                        text,
                        range: range.clone(),
                    })
            });
            let next = match accepted {
                Some(range) => {
                    let end = range.end;
                    found(range);
                    end
                }
                // A rejected match may hide a good one that starts inside it.
                None => m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8),
            };
            at = next.max(at + 1);
            while at < text.len() && !text.is_char_boundary(at) {
                at += 1;
            }
            if at >= text.len() {
                break;
            }
        }
    }
}
