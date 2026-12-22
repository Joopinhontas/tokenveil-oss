//! Ordinary French and English words, to tell names written in lowercase.
//!
//! The list is built by `tools/models/words/build.py`.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::generic::is_surname_word;
use crate::handles::is_given_name;
use crate::names::TECHNOLOGY;

static WORDS: LazyLock<HashSet<&str>> =
    LazyLock::new(|| include_str!("words.txt").lines().collect());

/// Whether the web writes this word in lowercase most of the time.
pub(crate) fn is_ordinary(word: &str) -> bool {
    word.chars().count() < 3
        || WORDS.contains(word)
        || word
            .split_once(['\'', '’'])
            .is_some_and(|(_, word)| is_ordinary(word))
}

/// English words that the web writes in lowercase too rarely to be in the
/// list above: "executive", "maintainer". From SCOWL by way of Debian's
/// `american-english`, under the notice of `words-en.LICENSE`.
static RARE: LazyLock<HashSet<&str>> =
    LazyLock::new(|| include_str!("words-en.txt").lines().collect());

/// French words that are often capitalised, in titles and names of bodies.
#[rustfmt::skip]
const TITLES: &[&str] = &[
    "groupe", "président", "présidente", "directeur", "directrice", "direction", "conseil", "ministère", "ministre", "université", "école",
    "académie", "société", "état", "église", "royal", "royale", "national", "nationale", "agence", "commission", "comité", "association",
    "fédération", "institut", "chambre", "préfecture", "mairie", "hôpital", "clinique", "lycée", "collège", "musée", "théâtre", "banque",
    "pôle", "cellule", "filière", "syndicat", "syndic", "trésorerie", "paie", "achats", "logistique", "juridique", "événementiel", "prévoyance",
    "assurance", "mutuelle", "annuel", "annuelle", "générale", "général", "technique", "standard", "administratif", "administrative",
];

/// Whether a word is in any dictionary, however rare. Proves that a value is
/// no account, not that it is no name: "Abbey" is both.
pub(crate) fn is_in_dictionary(word: &str) -> bool {
    is_ordinary(word) || RARE.contains(word) || TITLES.contains(&word)
}

/// "glacés" is a form of "glacer": the list has the frequent forms only.
pub(crate) fn is_inflected(word: &str) -> bool {
    const ENDINGS: &[(&str, &str)] = &[
        ("ées", "er"),
        ("és", "er"),
        ("ée", "er"),
        ("é", "er"),
        ("ales", "al"),
        ("ale", "al"),
        ("aux", "al"),
        ("euses", "eux"),
        ("euse", "eux"),
        ("ives", "if"),
        ("ive", "if"),
        ("es", "e"),
        ("es", ""),
        ("s", ""),
    ];
    word.chars().count() >= 5
        && ENDINGS.iter().any(|(ending, base)| {
            word.strip_suffix(ending).is_some_and(|stem| {
                stem.chars().count() >= 3 && WORDS.contains(format!("{stem}{base}").as_str())
            })
        })
}

/// Whether a lowercase word is too well known to be somebody's name: each one
/// that is not costs a second run of the models on the text around it.
fn is_known(word: &str) -> bool {
    let known = |word: &str| {
        is_ordinary(word)
            || TECHNOLOGY.contains(&word)
            || is_in_dictionary(word) && !is_given_name(word) && !is_surname_word(word)
    };
    known(word) || word.contains('-') && word.split('-').all(known)
}

/// `clusion` in "con-" then "clusion" on the next line: half of a known word,
/// cut by the margin of a manual.
fn is_half(text: &str, start: usize, word: &str) -> bool {
    const HYPHENS: [char; 2] = ['-', '\u{2010}'];
    let last = |text: &str| {
        let word = text.rsplit(|c: char| !c.is_alphabetic()).next();
        word.unwrap_or_default().to_owned()
    };
    let first = |text: &str| {
        let word = text.split(|c: char| !c.is_alphabetic()).next();
        word.unwrap_or_default().to_owned()
    };
    let before = text[..start].trim_end();
    if text[before.len()..start].contains('\n') {
        if let Some(head) = before.strip_suffix(HYPHENS) {
            return is_known(&(last(head) + word));
        }
    }
    let head = word.trim_end_matches(HYPHENS);
    let after = text[start + head.len()..].strip_prefix(HYPHENS);
    let next = after.map(|after| (after, after.trim_start()));
    next.is_some_and(|(after, next)| {
        after[..after.len() - next.len()].contains('\n')
            && is_known(&(head.to_owned() + &first(next)))
    })
}

/// The text with a capital on each word that looks like a name written in
/// lowercase, and the places of these words. The models only see names by
/// their capital. Positions are unchanged.
pub(crate) fn with_capitals(text: &str) -> (String, Vec<usize>) {
    let mut changed = Vec::new();
    let mut result = String::new();
    let mut copied = 0;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let from = at;
        at += line.len();
        // Code and structured data, where such words are identifiers.
        if line.contains(['{', '}', '<', '>', ';', '=', '|', '$', '\\', '\t']) {
            continue;
        }
        for word in line.split([' ', '\n', '\r']) {
            let word = word.trim_start_matches(['"', '\'', '(', '«', '[']);
            let word = word.trim_end_matches(['.', ',', '!', '?', ':', ')', '"', '\'', '»', ']']);
            let word = word.rsplit(['\'', '’']).next().unwrap_or(word);
            let candidate = (3..=20).contains(&word.chars().count())
                && word.chars().all(|c| c.is_lowercase() || c == '-')
                && word.contains(char::is_alphabetic)
                && !is_known(word);
            let Some(first) = word.chars().next().filter(|_| candidate) else {
                continue;
            };
            let mut capital = first.to_uppercase();
            let (Some(capital), None) = (capital.next(), capital.next()) else {
                continue;
            };
            if capital.len_utf8() != first.len_utf8() {
                continue;
            }
            let start = from + (word.as_ptr() as usize - line.as_ptr() as usize);
            if is_half(text, start, word) {
                continue;
            }
            result.push_str(&text[copied..start]);
            result.push(capital);
            copied = start + first.len_utf8();
            changed.push(start);
        }
    }
    result.push_str(&text[copied..]);
    (result, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_words_of_sentences_get_a_capital() {
        assert_eq!(
            with_capitals("vu avec anouk tanaka hier, c'est validé"),
            (
                "vu avec Anouk Tanaka hier, c'est validé".to_owned(),
                vec![8, 14]
            )
        );
        for text in [
            "the build is broken since yesterday",
            "let anouk = tanaka;",
            "lines are joined to a different con-\n     clusion as before",
        ] {
            assert_eq!(with_capitals(text), (text.to_owned(), vec![]));
        }
        // Together they make no word.
        assert_eq!(with_capitals("ask quven-\nzhane").1, [4, 11]);
    }
}
