//! How far a name goes. The models often stop in the middle: a first name
//! without its surname, a street without its number. Half a name still says
//! who it is.

use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::generic::{is_common_body, is_surname_word};
use crate::handles::is_given_name;
use crate::lexicon::{is_family, is_given};
use crate::names::{ADDRESS_WORDS, TECHNOLOGY};
use crate::ner::Name;
use crate::words::is_in_dictionary;

const PARTICLE: &str = r"(?:(?i:de|du|des|la|le|les|van|von|der|den|di|da|dos|do|del|della|el|al|ben|bin|ter|ten|zu|mc|mac|st\.?) |d['’]|l['’]|O['’]|N['’])";

struct Patterns {
    next_word: Regex,
    initials_after: Regex,
    nickname: Regex,
    lowercase: Regex,
    hyphen: Regex,
    lowercase_given: Regex,
    letter_after: Regex,
    word_before: Regex,
    number_before: Regex,
    number_after: Regex,
    door: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        next_word: Regex::new(&format!(
            r"^[ -]{PARTICLE}{{0,3}}(\p{{Lu}}[\p{{L}}'’]+(?:-\p{{Lu}}[\p{{L}}'’]+)*)"
        ))
        .ok()?,
        lowercase: Regex::new(r"^ (?:(?:le|la|de|du|des|van|von|der|den|el|al|ben|di|da) ){1,2}(\p{Ll}{3,})\b")
            .ok()?,
        hyphen: Regex::new(r"^-\p{Ll}{2,}").ok()?,
        lowercase_given: Regex::new(r"^ (\p{Ll}{3,})\b").ok()?,
        letter_after: Regex::new(r"^ \p{Lu}\b").ok()?,
        // `Jonathan "Jon" Ferris`
        nickname: Regex::new(r#"^ ["“«(']\p{Lu}\p{L}+["”»)'] (?:\p{Lu}[\p{L}'’-]+)"#).ok()?,
        initials_after: Regex::new(r"^,? (?:\p{Lu}\.[ -]?){1,3}").ok()?,
        word_before: Regex::new(&format!(
            r"(?:^|[^\p{{L}}\p{{N}}._@/-])((?:(\p{{Lu}}[\p{{L}}'’]+(?:-\p{{Lu}}[\p{{L}}'’]+)*)|\p{{Lu}}\.(?: ?\p{{Lu}}\.)?)[ -])?{PARTICLE}{{0,3}}$"
        ))
        .ok()?,
        number_before: Regex::new(
            r"(?i)(?:^|[^\p{L}\p{N}.,/-])((?:\d{1,4}/)?\d{1,4}(?:-\d{1,4})?(?: ?(?:bis|ter|quater|[a-d]))?,? )$",
        )
        .ok()?,
        number_after: Regex::new(r"(?i)^,? (?:n[°ºo]\.? ?)?\d{1,4}(?: ?(?:bis|ter|[a-d]))?\b").ok()?,
        door: Regex::new(
            r"(?i)^,? (?:(?:apt|appt|appartement|apartment|flat|unit|suite|ste|b[âa]t|b[âa]timent|building|floor|étage|porte|esc|escalier|piso|puerta|int|interno|scala|top|stiege|app)\.? ?(?:n[°º] ?)?[\p{L}\d]{1,3}\b|\d{1,2} ?(?:[ºª°]|er|e|ème|th|st|nd|rd)\.? ?(?:étage|floor|piso|izq|dcha|centro|[a-d]\b)?\.?)",
        )
        .ok()?,
    })
});

/// Whether a capitalised word next to a name belongs to it.
fn is_part(word: &str) -> bool {
    let lower = word.to_lowercase();
    (!is_in_dictionary(&lower) || is_given_name(&lower) || is_surname_word(&lower))
        && !TECHNOLOGY.contains(&lower.as_str())
        && !is_common_body(word)
        && !ADDRESS_WORDS.contains(&lower.as_str())
}

/// "Carole Estrade": a word of the dictionary that is a surname too, written
/// with its capital right after a first name that is no word itself.
fn is_surname_after(before: &str, word: &str) -> bool {
    let first = before.rsplit(' ').next().unwrap_or_default();
    let lower = word.to_lowercase();
    before.chars().count() == first.chars().count()
        && first.starts_with(char::is_uppercase)
        && is_given(first)
        && !is_in_dictionary(&first.to_lowercase())
        && lower.chars().count() >= 4
        && is_family(&lower)
        && !TECHNOLOGY.contains(&lower.as_str())
        && !is_common_body(word)
}

pub(crate) fn extend(text: &str, range: Range<usize>, name: Name) -> Range<usize> {
    let Some(patterns) = PATTERNS.as_ref() else {
        return range;
    };
    let value = &text[range.clone()];
    let (mut start, mut end) = (range.start, range.end);
    // Only what is written like a name: not `alice` in a line of code.
    if name == Name::Person && value.chars().all(|c| c.is_lowercase() || c == ' ') {
        // "jean-baptiste"
        if let Some(rest) = patterns.hyphen.find(&text[end..]) {
            if is_given(&rest.as_str()[1..]) {
                end += rest.len();
            }
        }
        // "declan le goff"
        if let Some(rest) = patterns.lowercase.captures(&text[end..]) {
            if rest
                .get(1)
                .is_some_and(|word| !is_in_dictionary(word.as_str()))
            {
                end += rest.get(0).map_or(0, |m| m.len());
            }
        }
        // "yao kouassi serge"
        if value.contains(' ') {
            let next = patterns.lowercase_given.captures(&text[end..]);
            if let Some(word) = next.as_ref().and_then(|next| next.get(1)) {
                if is_given(word.as_str()) && !is_surname_word(word.as_str()) {
                    end += word.end();
                }
            }
        }
        return start..end;
    }
    if !value.starts_with(char::is_uppercase) && name == Name::Person
        || value.contains(['@', '/', '\\', '_'])
    {
        return range;
    }
    let mut from = start.saturating_sub(80);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    match name {
        Name::Person => {
            for _ in 0..2 {
                let Some(next) = patterns.next_word.captures(&text[end..]) else {
                    break;
                };
                // "NGUYEN Thi Mai"
                let capitals = value.chars().all(char::is_uppercase) && end > range.end;
                let Some(word) = next.get(1).filter(|word| {
                    is_part(word.as_str())
                        || capitals && is_given(word.as_str())
                        || is_surname_after(&text[start..end], word.as_str())
                }) else {
                    break;
                };
                // "Claire Martin-like", "Paul Durand_2"
                if text[end + word.end()..].starts_with(['_', '@', '/', '(', '=']) {
                    break;
                }
                end += word.end();
            }
            // "Park Ji" of "Park Ji-woo"
            if let Some(rest) = patterns.hyphen.find(&text[end..]) {
                let last = text[start..end].rsplit(' ').next().unwrap_or_default();
                if is_given(&format!("{last}{}", rest.as_str())) {
                    end += rest.len();
                }
            }
            if let Some(rest) = patterns.nickname.find(&text[end..]) {
                end += rest.len();
            }
            if let Some(initials) = patterns.initials_after.find(&text[end..]) {
                end += initials.as_str().trim_end().len();
            } else if let Some(letter) = patterns.letter_after.find(&text[end..]) {
                // "Sandeep K: here"
                if text[end + letter.len()..].starts_with([':', ',', ')', '\n'])
                    || end + letter.len() == text.len()
                {
                    end += letter.len();
                }
            }
            for _ in 0..2 {
                let Some(before) = patterns.word_before.captures(&text[from..start]) else {
                    break;
                };
                let whole = before.get(0).map_or("", |m| m.as_str());
                let particles = before.get(1).map_or_else(
                    || whole.trim_start_matches(|c: char| !c.is_alphabetic()),
                    |word| &text[from + word.end()..start],
                );
                let accepted = match (before.get(1), before.get(2)) {
                    (Some(all), Some(word)) => {
                        let particle = [
                            "De", "Du", "Van", "Von", "El", "Al", "Le", "La", "Ben", "Di", "Da",
                        ];
                        (is_part(word.as_str()) || particle.contains(&word.as_str()))
                            .then(|| from + all.start())
                    }
                    // "M." is a title before it is an initial.
                    (Some(all), None) if all.as_str().trim() != "M." => Some(from + all.start()),
                    _ => None,
                };
                match accepted {
                    Some(at) => start = at,
                    None => {
                        // "De La Rochette", but "la famille de Martin".
                        if particles.starts_with(char::is_uppercase) && particles.len() > 2 {
                            start -= particles.len();
                        }
                        break;
                    }
                }
            }
        }
        Name::Location => {
            let words = || {
                value
                    .split(|c: char| !c.is_alphabetic() && c != '-')
                    .map(str::to_lowercase)
            };
            let street = words().any(|word| {
                ADDRESS_WORDS.contains(&word.as_str())
                    || [
                        "straße", "strasse", "gasse", "weg", "platz", "allee", "ufer", "straat",
                        "laan", "plein", "gatan", "gade", "vej",
                    ]
                    .iter()
                    .any(|end| word.len() > end.len() + 2 && word.ends_with(end))
            });
            if street {
                if let Some(number) = patterns
                    .number_before
                    .captures(&text[from..start])
                    .and_then(|c| c.get(1))
                {
                    start = from + number.start();
                }
                if !value.contains(|c: char| c.is_ascii_digit()) && start == range.start {
                    if let Some(number) = patterns.number_after.find(&text[end..]) {
                        end += number.end();
                    }
                }
                for _ in 0..3 {
                    let Some(door) = patterns.door.find(&text[end..]) else {
                        break;
                    };
                    end += door.end();
                }
            }
        }
        Name::Organization => {}
    }
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_addresses_are_whole() {
        for (text, hit, name, whole) in [
            (
                "vu avec Kimberly Strand hier",
                "Kimberly",
                Name::Person,
                "Kimberly Strand",
            ),
            (
                "vu avec Solène Marchetti hier",
                "Solène",
                Name::Person,
                "Solène Marchetti",
            ),
            ("Adebayo, B. est là", "Adebayo", Name::Person, "Adebayo, B."),
            (
                "M. Yannick Le Dantec, ok",
                "Yannick",
                Name::Person,
                "Yannick Le Dantec",
            ),
            (
                "De La Rochette signe",
                "Rochette",
                Name::Person,
                "De La Rochette",
            ),
            ("J. K. Okonjo signe", "Okonjo", Name::Person, "J. K. Okonjo"),
            (
                "merci Claire Merci beaucoup",
                "Claire",
                Name::Person,
                "Claire",
            ),
            (
                "au 7 bis impasse des Charmilles.",
                "impasse des Charmilles",
                Name::Location,
                "7 bis impasse des Charmilles",
            ),
            (
                "Avenida de la Luz, 17, 2º izq. ok",
                "Avenida de la Luz",
                Name::Location,
                "Avenida de la Luz, 17, 2º izq.",
            ),
            (
                "48 Kestrel Way, Flat 2B",
                "Kestrel Way",
                Name::Location,
                "48 Kestrel Way, Flat 2B",
            ),
            ("le 12 mai Lyon", "Lyon", Name::Location, "Lyon"),
        ] {
            let at = text.find(hit).unwrap();
            let range = extend(text, at..at + hit.len(), name);
            assert_eq!(&text[range], whole, "{text}");
        }
    }
}
