//! Secrets told by a reference, not by their value: "the usual one", "comme
//! d'habitude", "celui de Paul".
//!
//! The reference is no secret and the value often comes right after it.

use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::context::is_word_and_number;
use crate::plausible::looks_like_password;

/// What announces a secret, the verb or the sign, then the first words of a
/// reference. A name with an underscore, or a value in quotes, belongs to a
/// configuration: there the words are the value.
static REFERENCE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?im)(?:^|[^\w-])(?:pass(?:word|phrase|code|wort)?|pwd|mdp|mots? de passe|kennwort|contrase[nñ]a|clave|senha|wachtwoord|has[lł]o|l[oö]senord|pin|code(?: [\p{L}'-]+)?|login|identifiants?|credentials?|wi-?fi)",
        r"(?: ?[:=] | (?:is|was|est|était|reste|stays|remains|ist|bleibt|es|è|é|is nog|jest) (?:still |always |toujours |encore |just |immer |noch |siempre |sempre )?| ?: ?)",
        r"(",
        r"(?:the|my|our|your|his|her|their|\p{L}+'s) (?:usual|same|regular|old one|previous one|last one|other one|default one)\b|(?:usual|old|previous|last) one\b",
        r"|(?:exactly |still |always |just )?same(?: as\b| one\b| again\b| like\b|[ .]*$)|the one\b|unchanged\b|ditto\b|idem\b|as (?:usual|before|always|ever)\b|like (?:last|before|always|the)\b|see (?:the|my|your|our|below|above|attached)\b|ask \p{L}+",
        r"|(?:toujours |encore |c'est )?(?:le|la|les) (?:m[êe]mes?|habituel(?:le)?|pr[ée]c[ée]dent|dernier|derni[èe]re)\b|m[êe]me (?:que|qu'|chose)|celui\b|celle\b|comme (?:d'hab|avant|la derni|toujours|l'an|hier|pour|sur)|inchang[ée]e?\b|identique\b|l'habituel(?:le)?\b|l'ancien(?:ne)?\b|voir (?:le|la|les|dans|avec|sur|ci-)|(?:demande[rz]?|vois|voyez) (?:à|avec|au)\b",
        r"|(?:immer noch |noch )?(?:das|der|die) (?:gleiche|selbe|[üu]bliche|alte|vom|von)\b|dasselbe\b|wie (?:immer|[üu]blich|gehabt|letztes|beim)\b|unver[äa]ndert\b|siehe\b",
        r"|(?:el|la|lo) (?:de siempre|mism[oa]|habitual|anterior|de \p{L}+)\b|como siempre\b|ver (?:el|la)\b",
        r"|(?:il|la|lo|al) (?:solit[oa]|stess[oa]|precedente)\b|come (?:sempre|al solito|prima)\b|quell[oa] (?:di|del|della)\b",
        r"|(?:a|o) (?:mesm[oa]|de sempre|habitual|anterior)\b|igual (?:a|à|ao)\b",
        r"|(?:het|de) (?:zelfde|gebruikelijke|oude)\b|(?:hetzelfde|dezelfde)\b|zoals (?:altijd|gewoonlijk|vorige)\b",
        r"|t[ao] sam[oe]\b|jak zwykle\b|samma som\b",
        r")",
    ))
    .ok()
});

/// A reference, and the value given after it on the same line if there is one.
pub(crate) struct Reference {
    pub(crate) words: Range<usize>,
    pub(crate) value: Option<Range<usize>>,
}

pub(crate) fn find(text: &str) -> Vec<Reference> {
    let Some(expression) = REFERENCE.as_ref() else {
        return Vec::new();
    };
    expression
        .captures_iter(text)
        .filter_map(|found| found.get(1))
        .filter_map(|start| read(text, start.start()))
        .collect()
}

/// Reads the reference that starts at `at` up to the value or the end of the
/// sentence.
fn read(text: &str, at: usize) -> Option<Reference> {
    let line = text[at..].lines().next().unwrap_or_default();
    let mut end = at;
    let mut value = None;
    // The sign right before a word: "the old one: tulip".
    let mut opened = false;
    let mut words = line.split_whitespace().peekable();
    let mut closed = false;
    let mut read = 0;
    while let Some(raw) = words.next().filter(|_| read < 20) {
        read += 1;
        let start = raw.as_ptr() as usize - text.as_ptr() as usize;
        let core = raw.trim_matches(|c: char| "\"'`()[]*,.;:«»“”".contains(c));
        let from = start + (core.as_ptr() as usize - raw.as_ptr() as usize);
        opened |= raw.starts_with(['(', '"', '`', '«', '*', '“']) && closed_after(raw);
        let digits = core.len() >= 4 && core.bytes().all(|b| b.is_ascii_digit());
        let code = core.len() >= 4
            && core.contains(|c: char| c.is_ascii_digit())
            && core
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
        if !core.is_empty()
            && (digits && !is_year(core)
                || code
                || looks_like_password(core)
                || is_word_and_number(core)
                || opened && words.peek().is_none() && core.chars().count() >= 4)
        {
            value = Some(from..from + core.len());
            break;
        }
        if matches!(raw, "->" | "=>" | "→" | "=" | ":" | "-") {
            opened = raw != "-";
            closed = true;
            continue;
        }
        if !closed {
            end = from + core.len();
        }
        opened = raw.ends_with(':');
        if raw.ends_with([',', ';', ':', ')']) || raw.starts_with('(') {
            closed = true;
        }
        if raw.ends_with(['.', '!', '?']) {
            break;
        }
    }
    // A long run of words without any sign may be a passphrase.
    let words = text.get(at..end)?.split_whitespace().count();
    (end > at && words <= 10).then_some(Reference {
        words: at..end,
        value,
    })
}

/// "(tulip)", "`tulip`": one word between its signs.
fn closed_after(raw: &str) -> bool {
    raw.trim_end_matches(['.', ','])
        .ends_with([')', '"', '`', '»', '*', '”'])
}

fn is_year(digits: &str) -> bool {
    digits.len() == 4 && (digits.starts_with("19") || digits.starts_with("20"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(&str, Option<&str>)> {
        find(text)
            .into_iter()
            .map(|found| (&text[found.words], found.value.map(|value| &text[value])))
            .collect()
    }

    #[test]
    fn references_give_way_to_the_value_after_them() {
        for (text, words, value) in [
            (
                "Password is the usual one, jqbdmzjo622.",
                "the usual one",
                Some("jqbdmzjo622"),
            ),
            ("mot de passe : comme d'habitude", "comme d'habitude", None),
            (
                "mdp : celui de Paul, jqbdmzjo622",
                "celui de Paul",
                Some("jqbdmzjo622"),
            ),
            (
                "Kennwort: wie immer, jqbdmzjo622",
                "wie immer",
                Some("jqbdmzjo622"),
            ),
            ("PIN is the usual one, 4471", "the usual one", Some("4471")),
            (
                "password: same as before (tulipe)",
                "same as before",
                Some("tulipe"),
            ),
        ] {
            assert_eq!(read(text), [(words, value)], "{text}");
        }
    }

    #[test]
    fn values_are_not_references() {
        for text in [
            "DB_PASSWORD=the usual one",
            "password: \"the usual one\"",
            "password: usual suspects rule okay",
            "the code is in the repository",
        ] {
            assert_eq!(read(text), [], "{text}");
        }
    }
}
