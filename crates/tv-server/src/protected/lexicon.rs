//! Words that a protected term must not be.

use std::collections::HashSet;

use serde::Serialize;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

const WORDS: &str = include_str!("../../../tv-engine/src/words.txt");
const ENGLISH: &str = include_str!("../../../tv-engine/src/words-en.txt");
const TECHNICAL: &str = include_str!("../../../tv-engine/src/technical.txt");
const GIVEN_NAMES: &str = include_str!("../../../tv-engine/src/names-given.txt");
const TOWNS: &str = include_str!("../../../tv-engine/src/towns.txt");
const PUBLIC_DOMAINS: &str = include_str!("../../../tv-engine/src/public-domains.txt");

/// Longest term, in characters.
const LONGEST: usize = 200;
/// Letters and digits below which a term is found everywhere.
const SHORTEST: usize = 3;

/// Too frequent to be in the lists of words.
const SMALL_WORDS: &[&str] = &[
    "a", "an", "and", "au", "aux", "d", "de", "des", "du", "en", "et", "for", "in", "l", "la",
    "le", "les", "of", "on", "s", "the", "to", "un", "une",
];

/// Why a term would mask what it should not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Danger {
    Empty,
    TooShort,
    TooLong,
    /// Digits and signs only: dates, amounts, postcodes.
    Number,
    CommonWord,
    FirstName,
    Place,
    Technical,
    PublicDomain,
}

/// Without case nor accents, for comparisons.
pub fn folded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let letters = text.nfd().filter(|c| !is_combining_mark(*c));
    letters.flat_map(char::to_lowercase).collect()
}

/// Built for one import, then dropped: it weighs ten megabytes, and nobody
/// imports every day.
pub struct Lexicon {
    words: HashSet<String>,
    technical: HashSet<String>,
    given_names: HashSet<String>,
    towns: HashSet<String>,
    domains: HashSet<&'static str>,
}

impl Lexicon {
    pub fn load() -> Self {
        let set = |text: &str| -> HashSet<String> { text.lines().map(folded).collect() };
        let mut words = set(WORDS);
        words.extend(ENGLISH.lines().map(folded));
        Self {
            words,
            technical: set(TECHNICAL),
            given_names: set(GIVEN_NAMES),
            towns: set(TOWNS),
            domains: PUBLIC_DOMAINS.lines().collect(),
        }
    }

    /// Why a term must not be protected without a second thought. `folded` is
    /// the same term through [`folded`].
    pub fn danger(&self, term: &str, folded: &str) -> Option<Danger> {
        let letters = folded.chars().filter(|c| c.is_alphanumeric()).count();
        if letters == 0 {
            return Some(Danger::Empty);
        }
        if term.chars().count() > LONGEST {
            return Some(Danger::TooLong);
        }
        // One ideogram is a syllable or a word.
        let is_wide = |c: char| matches!(c, '\u{3040}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}');
        if letters < SHORTEST && !folded.contains(is_wide) {
            return Some(Danger::TooShort);
        }
        if !folded.contains(char::is_alphabetic) {
            return Some(Danger::Number);
        }
        if self.domains.contains(folded) {
            return Some(Danger::PublicDomain);
        }
        if self.towns.contains(folded) {
            return Some(Danger::Place);
        }
        let words: Vec<&str> = folded
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        // "La Poste" and "bon marché" are in ordinary sentences too.
        let common = |word: &&str| self.words.contains(*word) || SMALL_WORDS.contains(word);
        if words.len() <= 3 && words.iter().all(common) {
            return Some(Danger::CommonWord);
        }
        if self.given_names.contains(folded) {
            return Some(Danger::FirstName);
        }
        if self.technical.contains(folded) {
            return Some(Danger::Technical);
        }
        None
    }
}
