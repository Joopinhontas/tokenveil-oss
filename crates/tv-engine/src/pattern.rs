//! Regular expressions that share their working memory between threads.
//!
//! An expression of the `regex` crate keeps the working memory of up to nine
//! threads for ever, about half a megabyte each time. With the 500 expressions
//! of the engine, a server that reads texts on several threads kept more than a
//! gigabyte that way. Here an expression keeps what it needs to run on
//! [`KEPT`] threads at once, whichever they are. What it finds is the same.

use std::ops::{Index, Range};
use std::sync::Mutex;

use regex_automata::meta;
use regex_automata::util::captures;
use regex_automata::util::iter::Searcher;
use regex_automata::Input;

use crate::ner::pool::lock;

pub(crate) type Error = Box<meta::BuildError>;

/// What reads a text at the same time as another makes its own and drops it.
const KEPT: usize = 1;

/// In bytes. The limit of the `regex` crate for an expression; for its cache, a
/// quarter of it: the same speed on 100 KB, and half the memory.
const LARGEST: usize = 10 * (1 << 20);
const LARGEST_CACHE: usize = 1 << 19;

pub(crate) struct Regex {
    regex: meta::Regex,
    idle: Mutex<Vec<meta::Cache>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Match<'t> {
    text: &'t str,
    start: usize,
    end: usize,
}

impl<'t> Match<'t> {
    pub(crate) fn as_str(&self) -> &'t str {
        &self.text[self.start..self.end]
    }

    pub(crate) fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    pub(crate) fn start(&self) -> usize {
        self.start
    }

    pub(crate) fn end(&self) -> usize {
        self.end
    }

    pub(crate) fn len(&self) -> usize {
        self.end - self.start
    }
}

pub(crate) struct Captures<'t> {
    text: &'t str,
    groups: captures::Captures,
}

impl<'t> Captures<'t> {
    pub(crate) fn get(&self, group: usize) -> Option<Match<'t>> {
        self.matched(self.groups.get_group(group))
    }

    pub(crate) fn name(&self, name: &str) -> Option<Match<'t>> {
        self.matched(self.groups.get_group_by_name(name))
    }

    /// Every group, the whole match first.
    pub(crate) fn iter(&self) -> impl Iterator<Item = Option<Match<'t>>> + '_ {
        self.groups.iter().map(|span| self.matched(span))
    }

    fn matched(&self, span: Option<regex_automata::Span>) -> Option<Match<'t>> {
        span.map(|span| Match {
            text: self.text,
            start: span.start,
            end: span.end,
        })
    }
}

/// Panics when the group is not in the match, like the `regex` crate.
impl Index<usize> for Captures<'_> {
    type Output = str;

    fn index(&self, group: usize) -> &str {
        self.get(group).map_or_else(
            || panic!("no group at index {group}"),
            |group| group.as_str(),
        )
    }
}

impl Regex {
    pub(crate) fn new(pattern: &str) -> Result<Self, Error> {
        // A table for the groups of a match, up to a megabyte for some gain
        // on texts that match everywhere: ours almost never do.
        let config = meta::Config::new()
            .onepass(false)
            .nfa_size_limit(Some(LARGEST))
            .hybrid_cache_capacity(LARGEST_CACHE);
        let regex = meta::Builder::new().configure(config).build(pattern)?;
        Ok(Self {
            regex,
            idle: Mutex::default(),
        })
    }

    fn with<R>(&self, work: impl FnOnce(&mut meta::Cache) -> R) -> R {
        let idle = lock(&self.idle).pop();
        let mut cache = idle.unwrap_or_else(|| self.regex.create_cache());
        let result = work(&mut cache);
        let mut idle = lock(&self.idle);
        if idle.len() < KEPT {
            idle.push(cache);
        }
        result
    }

    pub(crate) fn is_match(&self, text: &str) -> bool {
        let input = Input::new(text).earliest(true);
        self.with(|cache| self.regex.search_half_with(cache, &input))
            .is_some()
    }

    pub(crate) fn find<'t>(&self, text: &'t str) -> Option<Match<'t>> {
        self.find_at(text, 0)
    }

    pub(crate) fn find_at<'t>(&self, text: &'t str, start: usize) -> Option<Match<'t>> {
        let input = Input::new(text).span(start..text.len());
        let found = self.with(|cache| self.regex.search_with(cache, &input))?;
        Some(Match {
            text,
            start: found.start(),
            end: found.end(),
        })
    }

    pub(crate) fn find_iter<'t>(&self, text: &'t str) -> std::vec::IntoIter<Match<'t>> {
        let mut found = Vec::new();
        self.with(|cache| {
            let mut searcher = Searcher::new(Input::new(text));
            while let Some(next) =
                searcher.advance(|input| Ok(self.regex.search_with(cache, input)))
            {
                found.push(Match {
                    text,
                    start: next.start(),
                    end: next.end(),
                });
            }
        });
        found.into_iter()
    }

    pub(crate) fn captures<'t>(&self, text: &'t str) -> Option<Captures<'t>> {
        self.captures_at(text, 0)
    }

    pub(crate) fn captures_at<'t>(&self, text: &'t str, start: usize) -> Option<Captures<'t>> {
        let input = Input::new(text).span(start..text.len());
        let mut groups = self.regex.create_captures();
        self.with(|cache| self.regex.search_captures_with(cache, &input, &mut groups));
        groups.is_match().then_some(Captures { text, groups })
    }

    pub(crate) fn captures_iter<'t>(&self, text: &'t str) -> std::vec::IntoIter<Captures<'t>> {
        let mut found = Vec::new();
        self.with(|cache| {
            let mut searcher = Searcher::new(Input::new(text));
            loop {
                let mut groups = self.regex.create_captures();
                let next = searcher.advance(|input| {
                    self.regex.search_captures_with(cache, input, &mut groups);
                    Ok(groups.get_match())
                });
                if next.is_none() {
                    break;
                }
                found.push(Captures { text, groups });
            }
        });
        found.into_iter()
    }

    /// The pieces of `text` around each match.
    pub(crate) fn split<'t>(&self, text: &'t str) -> std::vec::IntoIter<&'t str> {
        let mut pieces = Vec::new();
        let mut start = 0;
        for gap in self.find_iter(text) {
            pieces.push(&text[start..gap.start]);
            start = gap.end;
        }
        pieces.push(&text[start..]);
        pieces.into_iter()
    }

    /// Place of a named group.
    pub(crate) fn group(&self, name: &str) -> Option<usize> {
        self.regex
            .group_info()
            .to_index(regex_automata::PatternID::ZERO, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_those_of_the_regex_crate() {
        let text = "Zoé 12, élan 7 - x\nAnouk 340; ,, fin 5";
        for pattern in [
            r"(?P<word>\p{L}+) (\d+)",
            r"\d*",
            r"(?m)^\p{Lu}(\p{Ll}+)?",
            "absent",
            r"(a)|(x)",
        ] {
            let (ours, theirs) = (
                Regex::new(pattern).unwrap(),
                regex::Regex::new(pattern).unwrap(),
            );
            assert_eq!(ours.is_match(text), theirs.is_match(text));
            let found: Vec<_> = ours.find_iter(text).map(|m| m.range()).collect();
            let expected: Vec<_> = theirs.find_iter(text).map(|m| m.range()).collect();
            assert_eq!(found, expected, "{pattern}");
            let groups: Vec<Vec<_>> = ours
                .captures_iter(text)
                .map(|c| c.iter().map(|m| m.map(|m| m.as_str())).collect())
                .collect();
            let expected: Vec<Vec<_>> = theirs
                .captures_iter(text)
                .map(|c| c.iter().map(|m| m.map(|m| m.as_str())).collect())
                .collect();
            assert_eq!(groups, expected, "{pattern}");
            let pieces: Vec<_> = ours.split(text).collect();
            assert_eq!(pieces, theirs.split(text).collect::<Vec<_>>(), "{pattern}");
            assert!(lock(&ours.idle).len() <= KEPT);
        }
    }
}
