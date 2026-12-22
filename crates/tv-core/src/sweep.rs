//! Search for values already known to be sensitive.
//!
//! The rule here is also the rule for restoration: a value is only put back
//! where this search would find it again, so a text restored by the session
//! is always masked again when it comes back.

use aho_corasick::{AhoCorasick, MatchKind};

use crate::variant::{self, Decoding, View};
use crate::{EntityType, RestorePolicy, SessionError};

/// A single character is never searched for.
const MIN_CHARS: usize = 2;
/// From this length, a value that is not a natural word is searched for
/// anywhere, even inside a longer word.
const MIN_ANYWHERE_CHARS: usize = 4;
/// Longer values are found by this prefix, then compared in full. It keeps
/// the automaton small when a session holds key blocks or certificates.
const MAX_PATTERN_BYTES: usize = 64;

/// How a known value is searched for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Any occurrence, whatever surrounds it.
    Anywhere,
    /// Occurrences that are not glued to other letters or digits.
    WholeWord,
}

/// `None` when the value is never searched for.
///
/// Names, places and organisations are natural words: `Max` must not mask
/// the beginning of `Maximum`, so they need word boundaries. Everything
/// else (credentials, e-mail addresses, numbers, hosts) is searched for
/// anywhere, because `preSECRETpost` exposes the secret just as well. Below
/// four characters a substring search would leave little of the text
/// readable, so those values need word boundaries too.
///
/// `glued` lifts the need for boundaries: the value was masked at least
/// once while glued to its neighbours, and that text may come back.
pub(crate) fn mode(value: &str, entity: &EntityType, glued: bool) -> Option<Mode> {
    let chars = value.chars().take(MIN_ANYWHERE_CHARS).count();
    if chars < MIN_CHARS {
        None
    } else if !glued && (chars < MIN_ANYWHERE_CHARS || entity.is_natural_word()) {
        Some(Mode::WholeWord)
    } else {
        Some(Mode::Anywhere)
    }
}

/// A credential is remembered whatever the confidence of its detection.
pub(crate) fn is_credential(entity: &EntityType) -> bool {
    RestorePolicy::CREDENTIALS.contains(&entity.as_str())
}

pub(crate) struct Pattern<'a, 'e> {
    pub value: &'a str,
    pub mode: Mode,
    /// The category decides which other spellings count: see [`forms`].
    pub entity: &'e EntityType,
    /// Nothing else is written that way, whatever the case.
    pub distinct: bool,
}

pub(crate) struct Hit {
    pub text: usize,
    pub start: usize,
    pub end: usize,
    pub pattern: usize,
}

/// Every occurrence of every pattern, overlapping ones included: a
/// leftmost-longest search reports one match per position and would leave
/// the end of `cd-ef` in clear in `ab-cd-ef` when `ab-cd` is known too.
pub(crate) fn search(
    patterns: &[Pattern<'_, '_>],
    texts: &[&str],
) -> Result<Vec<Hit>, SessionError> {
    if patterns.is_empty() {
        return Ok(Vec::new());
    }
    let matcher = AhoCorasick::builder()
        .match_kind(MatchKind::Standard)
        .build(patterns.iter().map(|p| prefix(p.value)))
        .map_err(|_| SessionError::Sweep)?;
    let mut hits = Vec::new();
    for (index, text) in texts.iter().enumerate() {
        let found = matcher
            .try_find_overlapping_iter(*text)
            .map_err(|_| SessionError::Sweep)?;
        for m in found {
            let pattern = &patterns[m.pattern().as_usize()];
            let (start, end) = (m.start(), m.start() + pattern.value.len());
            let whole = text.get(start..end) == Some(pattern.value);
            if whole && (pattern.mode == Mode::Anywhere || stands_alone(text, start, end)) {
                hits.push(Hit {
                    text: index,
                    start,
                    end,
                    pattern: m.pattern().as_usize(),
                });
            }
        }
    }
    variants(patterns, texts, &mut hits)?;
    Ok(hits)
}

/// One way a known value may be written.
struct Form {
    pattern: usize,
    text: String,
    /// The occurrence must start with a capital.
    capital: bool,
    /// The occurrence must be a word of its own.
    whole: bool,
    /// The end of a phone number: the digits just before it, a country
    /// code or a trunk zero, belong to the occurrence.
    tail: bool,
}

/// Common words that are also first names or surnames, in folded form: one
/// word of a known name is not searched for alone when it is in this list.
/// Written by hand for French and English, from no external source; a
/// deployment that needs more gives doubtful names a score under 0.5.
const COMMON_WORDS: [&str; 44] = [
    "petit",
    "grand",
    "blanc",
    "noir",
    "brun",
    "roux",
    "rose",
    "claire",
    "pierre",
    "juste",
    "franc",
    "france",
    "fleur",
    "prince",
    "marchand",
    "boulanger",
    "berger",
    "chevalier",
    "meunier",
    "page",
    "white",
    "black",
    "brown",
    "green",
    "young",
    "long",
    "king",
    "bell",
    "hill",
    "wood",
    "grace",
    "mark",
    "will",
    "bill",
    "rich",
    "price",
    "stone",
    "baker",
    "cook",
    "hope",
    "faith",
    "summer",
    "winter",
    "august",
];
/// A word of a name is searched for alone from this length.
const MIN_NAME_WORD_CHARS: usize = 4;
/// From this many digits, a value is also compared without separators.
const MIN_COMPACT_DIGITS: usize = 7;
/// Two phone numbers are the same when they end with the same digits, this
/// many at least, and differ by a country code or a trunk zero.
const MIN_PHONE_TAIL_DIGITS: usize = 8;
/// `00` and a country code of three digits.
const MAX_PHONE_PREFIX_DIGITS: usize = 5;

fn is_usable(form: &str) -> bool {
    form.chars().nth(MIN_CHARS - 1).is_some() && form.chars().any(char::is_alphanumeric)
}

/// The folded spellings of a value: itself, and for a name of two or three
/// words, the last word first (`Morel Claire`) and each capitalised word
/// alone (`Morel`). One word in lowercase may be a common word (`max`), so
/// a single capitalised word only matches with a capital; several words in
/// lowercase are a name whatever the case.
fn forms(index: usize, pattern: &Pattern<'_, '_>, out: &mut Vec<Form>) {
    let folded = variant::fold(pattern.value);
    let whole = pattern.mode == Mode::WholeWord;
    let natural = pattern.entity.is_natural_word();
    let words: Vec<&str> = folded.split(' ').filter(|w| !w.is_empty()).collect();
    if natural && (2..=3).contains(&words.len()) {
        let mut turned = vec![words[words.len() - 1]];
        turned.extend(&words[..words.len() - 1]);
        out.push(Form {
            pattern: index,
            text: turned.join(" "),
            capital: false,
            whole,
            tail: false,
        });
        // Only for people: a word of `Crédit Agricole` or `New York City`
        // alone is an ordinary word far too often.
        let person = pattern.entity.as_str() == "PERSON";
        for word in pattern.value.split(variant::joins).filter(|_| person) {
            let alone = variant::fold(word);
            let long = alone.chars().nth(MIN_NAME_WORD_CHARS - 1).is_some();
            if long
                && word.starts_with(char::is_uppercase)
                && !COMMON_WORDS.contains(&alone.as_str())
            {
                out.push(Form {
                    pattern: index,
                    text: alone,
                    capital: true,
                    whole: true,
                    tail: false,
                });
            }
        }
    }
    let capital = natural
        && !pattern.distinct
        && words.len() <= 1
        && pattern.value.starts_with(char::is_uppercase);
    out.push(Form {
        pattern: index,
        text: folded,
        capital,
        whole,
        tail: false,
    });
}

/// The spellings of a value without its separators, for values that hold a
/// long number: a phone number, an IBAN or a card number is written with
/// spaces, dots, dashes or nothing. A French phone number also has its
/// international form.
fn compact_forms(index: usize, pattern: &Pattern<'_, '_>, out: &mut Vec<Form>) {
    let digits = pattern.value.chars().filter(char::is_ascii_digit).count();
    if digits < MIN_COMPACT_DIGITS {
        return;
    }
    let compact: String = variant::fold(pattern.value)
        .chars()
        .filter(|c| !variant::separates(*c))
        .collect();
    let mut push = |text: String, tail: bool| {
        out.push(Form {
            pattern: index,
            text,
            capital: false,
            whole: true,
            tail,
        })
    };
    if pattern.entity.as_str() == "PHONE_NUMBER" && compact.bytes().all(|b| b.is_ascii_digit()) {
        // A phone number is the same number with or without its country
        // code and its trunk zero: `0470 12 34 56` and `+32 470 12 34 56`.
        // The length of a country code, one to three digits, is not known
        // here, so each is tried.
        let abroad = pattern.value.trim_start().starts_with('+') || compact.starts_with("00");
        let digits = compact.trim_start_matches('0');
        for cut in if abroad { 1..=3 } else { 0..=0 } {
            if let Some(tail) = digits
                .get(cut..)
                .filter(|t| t.len() >= MIN_PHONE_TAIL_DIGITS)
            {
                push(tail.to_owned(), true);
            }
        }
    }
    push(compact, false);
}

/// Adds the occurrences written another way: other letter case, accents,
/// spaces or separators, another order of the words of a name, and JSON,
/// percent, HTML or base64 encodings. Each hit covers the original bytes of
/// the variant.
fn variants(
    patterns: &[Pattern<'_, '_>],
    texts: &[&str],
    hits: &mut Vec<Hit>,
) -> Result<(), SessionError> {
    let (mut folded, mut compact) = (Vec::new(), Vec::new());
    for (index, pattern) in patterns.iter().enumerate() {
        forms(index, pattern, &mut folded);
        compact_forms(index, pattern, &mut compact);
    }
    folded.retain(|form| is_usable(&form.text));
    let build = |forms: &[Form]| {
        AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .build(forms.iter().map(|form| prefix(&form.text)))
            .map_err(|_| SessionError::Sweep)
    };
    if !folded.is_empty() {
        let matcher = build(&folded)?;
        for (index, text) in texts.iter().enumerate() {
            for decoding in Decoding::ALL {
                if let Some(view) = View::folded(text, decoding) {
                    scan(
                        &matcher,
                        &folded,
                        patterns,
                        (index, text),
                        &view,
                        decoding,
                        hits,
                    )?;
                }
            }
        }
    }
    if !compact.is_empty() {
        let matcher = build(&compact)?;
        for (index, text) in texts.iter().enumerate() {
            let digits = text.bytes().filter(u8::is_ascii_digit).count();
            if digits < MIN_COMPACT_DIGITS {
                continue;
            }
            let decoding = Decoding::Compact;
            if let Some(view) = View::folded(text, decoding) {
                scan(
                    &matcher,
                    &compact,
                    patterns,
                    (index, text),
                    &view,
                    decoding,
                    hits,
                )?;
            }
        }
    }
    Ok(())
}

/// Reports the forms found in one view of one text.
fn scan(
    matcher: &AhoCorasick,
    forms: &[Form],
    patterns: &[Pattern<'_, '_>],
    (index, text): (usize, &str),
    view: &View,
    decoding: Decoding,
    hits: &mut Vec<Hit>,
) -> Result<(), SessionError> {
    let found = matcher
        .try_find_overlapping_iter(&view.text)
        .map_err(|_| SessionError::Sweep)?;
    for m in found {
        let form = &forms[m.pattern().as_usize()];
        let (start, end) = (m.start(), m.start() + form.text.len());
        if view.text.get(start..end) != Some(form.text.as_str()) {
            continue;
        }
        let mut start = start;
        if form.tail {
            let digits = view.text.as_bytes()[..start]
                .iter()
                .rev()
                .take(MAX_PHONE_PREFIX_DIGITS)
                .take_while(|b| b.is_ascii_digit())
                .count();
            start -= digits;
        }
        let before = view.before(start);
        let after = (end < view.text.len()).then_some(end);
        let near = (before.unwrap_or(start), after.unwrap_or(end - 1));
        let encoded = !matches!(decoding, Decoding::None | Decoding::Compact);
        if encoded && !view.decoded_between(near.0, near.1) {
            continue;
        }
        let Some((mut from, to)) = view.range(start, end) else {
            continue;
        };
        if text.get(from..to) == Some(patterns[form.pattern].value) {
            continue;
        }
        let source = |at: Option<usize>| at.and_then(|at| view.source(text, at));
        let (first, last) = (source(Some(start)), source(view.before(end)));
        if form.capital && !first.is_some_and(char::is_uppercase) {
            continue;
        }
        let alone = if decoding == Decoding::Compact {
            // Separators are gone from this view: the neighbours that count
            // are those of the original text. The `+` of an international
            // number belongs to it.
            if text[..from].ends_with('+') {
                from -= 1;
            }
            stands_alone(text, from, to)
        } else {
            is_boundary(source(before), first) && is_boundary(last, source(after))
        };
        if alone || !form.whole {
            hits.push(Hit {
                text: index,
                start: from,
                end: to,
                pattern: form.pattern,
            });
        }
    }
    Ok(())
}

fn prefix(value: &str) -> &str {
    let mut end = value.len().min(MAX_PATTERN_BYTES);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

/// Whether the range is a word of its own in `text`.
pub(crate) fn stands_alone(text: &str, start: usize, end: usize) -> bool {
    let (Some(before), Some(value), Some(after)) =
        (text.get(..start), text.get(start..end), text.get(end..))
    else {
        return false;
    };
    fits(value, before.chars().next_back(), after.chars().next())
}

/// Whether `value` stands as a word of its own between these neighbours.
pub(crate) fn fits(value: &str, before: Option<char>, after: Option<char>) -> bool {
    is_boundary(before, value.chars().next()) && is_boundary(value.chars().next_back(), after)
}

/// Two letters or two digits side by side belong to the same word. A change
/// between letters and digits (`Lebrun2024`) or a camelCase hump
/// (`getLebrun`) separates words, and so does any other character.
fn is_boundary(left: Option<char>, right: Option<char>) -> bool {
    match (left, right) {
        (Some(l), Some(r)) if l.is_alphanumeric() && r.is_alphanumeric() => {
            l.is_numeric() != r.is_numeric() || (l.is_lowercase() && r.is_uppercase())
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found_as(mode: Mode, values: &[&str], text: &str) -> Vec<String> {
        let person = EntityType::new("PERSON").unwrap();
        let other = EntityType::new("CUSTOM").unwrap();
        let patterns: Vec<Pattern<'_, '_>> = values
            .iter()
            .map(|value| Pattern {
                value,
                mode,
                distinct: false,
                entity: if mode == Mode::WholeWord {
                    &person
                } else {
                    &other
                },
            })
            .collect();
        search(&patterns, &[text])
            .unwrap()
            .iter()
            .map(|h| text[h.start..h.end].to_owned())
            .collect()
    }

    fn words(values: &[&str], text: &str) -> Vec<String> {
        found_as(Mode::WholeWord, values, text)
    }

    #[test]
    fn modes_by_category_and_length() {
        let entity = |name: &str| EntityType::new(name).unwrap();
        for (value, category, expected) in [
            ("Lebrun", "PERSON", Some(Mode::WholeWord)),
            ("Max", "PERSON", Some(Mode::WholeWord)),
            ("Li", "PERSON", Some(Mode::WholeWord)),
            ("L", "PERSON", None),
            ("Paris", "LOCATION", Some(Mode::WholeWord)),
            ("Acme", "ORGANIZATION", Some(Mode::WholeWord)),
            ("admin", "PASSWORD", Some(Mode::Anywhere)),
            ("abc", "PASSWORD", Some(Mode::WholeWord)),
            ("a", "PASSWORD", None),
            ("a@b.example", "EMAIL_ADDRESS", Some(Mode::Anywhere)),
            ("été1", "CUSTOM", Some(Mode::Anywhere)),
        ] {
            assert_eq!(mode(value, &entity(category), false), expected, "{value}");
        }
    }

    #[test]
    fn a_value_seen_glued_is_searched_anywhere() {
        let entity = |name: &str| EntityType::new(name).unwrap();
        assert_eq!(mode("Max", &entity("PERSON"), true), Some(Mode::Anywhere));
        assert_eq!(mode("ab", &entity("PASSWORD"), true), Some(Mode::Anywhere));
        assert_eq!(mode("a", &entity("PASSWORD"), true), None);
    }

    #[test]
    fn overlapping_values_are_all_reported() {
        assert_eq!(words(&["ab-cd", "cd-ef"], "ab-cd-ef"), ["ab-cd", "cd-ef"]);
    }

    #[test]
    fn a_shorter_value_is_found_when_the_longer_one_is_glued() {
        // Also found as the first word of the longer name: same range.
        let mut found = words(&["Anna", "Anna-Maria"], "Anna-Marian");
        found.dedup();
        assert_eq!(found, ["Anna"]);
    }

    #[test]
    fn anywhere_ignores_the_neighbours() {
        let hit = |text: &str| found_as(Mode::Anywhere, &["Zk9q"], text).len();
        for text in [
            "Zk9q",
            "preZk9qpost",
            "1Zk9q2",
            "éZk9qé",
            "_Zk9q_",
            "ZZk9qq",
        ] {
            assert_eq!(hit(text), 1, "{text}");
        }
        assert_eq!(hit("Zk9qZk9q"), 2);
    }

    #[test]
    fn word_boundaries() {
        let hit = |text: &str| !words(&["Lebrun"], text).is_empty();
        for text in [
            "Lebrun",
            "id=Lebrun;",
            "user_Lebrun_home",
            "Lebrun2024",
            "getLebrun",
            "LebrunInvoice",
            "«Lebrun»",
        ] {
            assert!(hit(text), "{text}");
        }
        for text in ["Lebrunette", "MACLebrun", "Lebruné", "xLebrunx"] {
            assert!(!hit(text), "{text}");
        }
        assert!(words(&["Max"], "Maximum, max, Max.").len() == 1);
        assert!(words(&["0612345678"], "106123456789").is_empty());
        assert!(!words(&["0612345678"], "tel0612345678x").is_empty());
    }

    #[test]
    fn long_values_are_compared_in_full() {
        let long = format!("{}-end", "k".repeat(300));
        let other = format!("{}-fin", "k".repeat(300));
        let text = format!("a {long} b {other} c {} d", "k".repeat(300));
        let hits = found_as(Mode::Anywhere, &[&long, &other], &text);
        assert_eq!(hits, [long, other]);
        let accents = "é".repeat(100);
        assert_eq!(found_as(Mode::Anywhere, &[&accents], &accents), [accents]);
    }
}
