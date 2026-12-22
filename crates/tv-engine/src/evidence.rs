//! People the models hesitate about.
//!
//! One model is right about a name with a probability of 0.5 as often as it is
//! wrong. Joined with the other model, the lists of names, the dictionaries
//! and the sentence, the same hint becomes a proof. Measured on the corpora:
//! capitalised words of no dictionary that are in the lists of names were a
//! person 28 times out of 33 from a joint probability of 0.1.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use crate::pattern::Regex;
use std::sync::LazyLock;

use crate::cover::Cover;
use crate::lexicon::{is_family, is_given, is_large_town};
use crate::names::TECHNOLOGY;
use crate::ner::{Doubt, Name};
use crate::scan::Finding;
use crate::words::is_in_dictionary;

/// Joint probability that makes a person of a word, by what is known of it.
const LISTED: f32 = 0.1;
const LISTED_WORD: f32 = 0.7;
const UNKNOWN: f32 = 0.5;
/// The same for a word written in lowercase, where a word of another language
/// or of code looks like a name.
const LOWER_LISTED: f32 = 0.25;
const LOWER_WORD: f32 = 0.65;

/// Score of a name sure enough to be searched for in the rest of the session.
const NAMED: f32 = 0.6;
const DOUBTFUL: f32 = 0.4;

/// Titles after which a lowercase word is a surname.
#[rustfmt::skip]
const TITLES: &[&str] = &[
    "madame", "monsieur", "mme", "mlle", "mr", "mrs", "ms", "miss", "mister", "doctor", "docteur", "dr", "maître", "maitre", "prof", "professor", "professeur", "frau", "herr", "señor", "señora", "signora", "signor",
    "sig", "mdm", "auntie", "uncle", "tata", "tonton", "pastor", "father", "sister", "nurse", "officer", "sergeant", "constable", "judge",
];

/// Days and months, which are first names and surnames too.
#[rustfmt::skip]
const CALENDAR: &[&str] = &[
    "mon", "tue", "wed", "thu", "fri", "sat", "sun", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec", "lun", "mer", "jeu", "ven", "sam", "dim",
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", "monday", "tuesday", "wednesday", "thursday",
    "friday", "saturday", "sunday", "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre", "lundi", "mardi",
    "mercredi", "jeudi", "vendredi", "samedi", "dimanche", "tmr", "tmrw",
];

struct Word {
    range: Range<usize>,
    /// Chances to be a person, then to be any name.
    person: f32,
    any: f32,
}

/// Joins what the models say of each word.
fn joined(doubts: &[Doubt]) -> Vec<Word> {
    let mut words: BTreeMap<(usize, usize), BTreeMap<usize, [f32; 3]>> = BTreeMap::new();
    for doubt in doubts {
        let models = words
            .entry((doubt.range.start, doubt.range.end))
            .or_default();
        let kept = models.entry(doubt.model).or_default();
        for (kept, new) in kept.iter_mut().zip(doubt.probabilities) {
            *kept = kept.max(new);
        }
    }
    let either = |models: &BTreeMap<usize, [f32; 3]>, of: fn(&[f32; 3]) -> f32| {
        let mut opinions: Vec<f32> = models.values().map(|p| of(p).min(1.0)).collect();
        // The limits above were measured with two models.
        opinions.sort_unstable_by(|a, b| b.total_cmp(a));
        1.0 - opinions.iter().take(2).map(|p| 1.0 - p).product::<f32>()
    };
    words
        .into_iter()
        .map(|((start, end), models)| Word {
            range: start..end,
            person: either(&models, |p| p[Name::Person as usize]),
            any: either(&models, |p| {
                p[Name::Person as usize] + p[Name::Organization as usize]
            }),
        })
        .collect()
}

/// People of `text` that no model was sure of. `known` are the people found by
/// other means.
pub(crate) fn people(text: &str, doubts: &[Doubt], known: &[Range<usize>]) -> Vec<Finding> {
    let mut people: Vec<Finding> = Vec::new();
    let words = joined(doubts);
    let covered = Cover::new(known.iter().cloned());
    let covered = |range: &Range<usize>| covered.touches(range);
    let mut seen = HashSet::new();
    for word in words {
        if !covered(&word.range) && is_person(text, &word) && seen.insert(word.range.clone()) {
            people.push(finding(text, word.range));
        }
    }
    let seeds: Vec<Range<usize>> = known
        .iter()
        .cloned()
        .chain(people.iter().map(|f| f.range.clone()))
        .collect();
    for seed in seeds {
        // Each name is reached once: the walk stops at those already found.
        for range in companions(text, seed, |range| {
            !covered(range) && seen.insert(range.clone())
        }) {
            people.push(finding(text, range));
        }
    }
    let holds = |range: &Range<usize>| {
        known
            .iter()
            .any(|known| known.start <= range.start && known.end >= range.end)
    };
    let pairs = titled_or_paired(text)
        .into_iter()
        .map(|range| (range, true));
    for (range, pair) in speakers(text)
        .into_iter()
        .map(|range| (range, false))
        .chain(pairs)
    {
        // Half of a pair found by a model is no reason to leave the other half:
        // the lines around lower its chances as often as not.
        let found = if pair { holds(&range) } else { covered(&range) };
        if !found && seen.insert(range.clone()) {
            people.push(Finding {
                range,
                entity: "PERSON",
                score: DOUBTFUL,
            });
        }
    }
    people
}

static DATE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?-u:\b)(?:(19[1-9]\d|200\d|201[0-2])[-/](?:0[1-9]|1[0-2])[-/][0-3]\d|[0-3]\d[-/.](?:0[1-9]|1[0-2])[-/.](19[1-9]\d|200\d|201[0-2]))(?-u:\b)",
    )
    .ok()
});

/// How far after a name its date of birth is looked for, in bytes.
const ROW: usize = 120;

/// Old dates on the row of a person, where no title of column tells what
/// they are: `(88, 'Marchetti', '1971-06-30')`. `ends` are those of the people.
pub(crate) fn births(text: &str, mut ends: Vec<usize>) -> Vec<Finding> {
    let Some(date) = DATE.as_ref() else {
        return Vec::new();
    };
    const CELL: [char; 4] = [',', ';', '\t', '|'];
    ends.sort_unstable();
    date.find_iter(text)
        .filter(|m| {
            let after = text[m.end()..].trim_start_matches(['\'', '"', ' ']);
            let before = text[..m.start()].trim_end_matches(['\'', '"', ' ']);
            let closed = after.is_empty()
                || after.starts_with([',', ';', '\t', '|', ')', ']', '\n', '\r', ':', '.']);
            // The closest person on the left is the one of the row.
            let person = ends[..ends.partition_point(|end| *end < m.start())].last();
            closed
                && before.ends_with(CELL)
                && person.is_some_and(|end| {
                    let between = &text[*end..m.start()];
                    between.len() <= ROW
                        && between.contains(CELL)
                        && !between.contains(['\n', ')', ']', '='])
                        && between
                            .split(CELL)
                            .all(|cell| cell.split_whitespace().count() <= 3)
                })
        })
        .map(|m| Finding {
            range: m.range(),
            entity: "DATE_OF_BIRTH",
            score: NAMED,
        })
        .collect()
}

fn finding(text: &str, range: Range<usize>) -> Finding {
    let value = &text[range.clone()];
    let sure = value.starts_with(char::is_uppercase)
        && value.chars().count() >= 4
        && !is_in_dictionary(&value.to_lowercase())
        && (is_given(value) || is_family(value));
    Finding {
        range,
        entity: "PERSON",
        score: if sure { NAMED } else { DOUBTFUL },
    }
}

fn is_person(text: &str, word: &Word) -> bool {
    let value = &text[word.range.clone()];
    if crate::generic::is_dish(text, &word.range)
        || crate::names::is_acronym(value, &text[..word.range.start])
    {
        return false;
    }
    let value = &text[word.range.clone()];
    let lower = value.to_lowercase();
    if !is_written_as_name(text, &word.range) || is_thing(value, &lower) {
        return false;
    }
    let (given, family) = (is_given(value), is_family(value));
    let ordinary = is_in_dictionary(&lower);
    if value.starts_with(char::is_uppercase) {
        return match (given || family, ordinary) {
            // The models take a lone name for a company as often as not.
            (true, false) => word.person >= LISTED || given && word.any >= 0.3,
            (true, true) => word.person >= LISTED_WORD,
            (false, false) => word.person >= UNKNOWN,
            (false, true) => false,
        };
    }
    !in_code(text, word.range.start)
        && match (given || family, ordinary) {
            (true, false) => word.person >= LOWER_LISTED,
            (true, true) => word.person >= LOWER_WORD,
            _ => false,
        }
        && is_french_or_english(text, &word.range)
}

/// Whether the words around are in the dictionaries. In another language every
/// word is unknown, and many look like names.
pub(crate) fn is_french_or_english(text: &str, range: &Range<usize>) -> bool {
    const REACH: usize = 60;
    let start = text.ceil_char_boundary(range.start.saturating_sub(REACH));
    let end = text.floor_char_boundary((range.end + REACH).min(text.len()));
    let mut around = [0, 0];
    let pieces = [&text[start..range.start], &text[range.end..end]];
    for piece in pieces {
        for word in piece.split(|c: char| !c.is_alphabetic()) {
            if word.chars().count() >= 3 && word.starts_with(char::is_lowercase) {
                around[usize::from(is_in_dictionary(word))] += 1;
            }
        }
    }
    around[1] >= 2 * around[0]
}

/// Products, countries, towns and dates.
pub(crate) fn is_thing(value: &str, lower: &str) -> bool {
    TECHNOLOGY.contains(&lower)
        || crate::compound::is_program_name(value)
        || CALENDAR.contains(&lower)
        || ["lorem", "ipsum", "dolor"].contains(&lower)
        || crate::generic::is_country(value)
        || crate::generic::is_common_body(value)
        || is_large_town(value)
        || crate::generic::is_household(lower) && !is_given(value) && !is_family(value)
        || crate::keys::kind_of(value).is_some()
}

/// Whether a word is alone, made of letters, and no part of code, of a path or
/// of an address.
fn is_written_as_name(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let letters = value.chars().count();
    let shape = letters >= 3
        && value.chars().all(char::is_alphabetic)
        // "apiKey"
        && (value.chars().skip(1).all(char::is_lowercase)
            || value.chars().all(char::is_uppercase)
            || value.starts_with("Mc")
            || value.starts_with("Mac"));
    let glue = |c: char| {
        matches!(
            c,
            '_' | '/' | '\\' | '@' | '$' | '#' | '%' | '&' | '+' | '~'
        )
    };
    let before = text[..range.start].chars().next_back();
    let mut after = text[range.end..].chars();
    let next = after.next();
    let dotted = matches!(next, Some('.' | ':' | '-'))
        && after
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == ':')
        && !value.starts_with(char::is_uppercase);
    shape
        && !before.is_some_and(|c| glue(c) || c == '.' || c == '-' || c == '=')
        && !next.is_some_and(|c| glue(c) || matches!(c, '(' | '=' | '['))
        && !dotted
}

/// Whether the line of `at` is code or data, where lowercase words are names
/// of things.
fn in_code(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    text[start..end].contains(['{', '}', '<', '>', ';', '=', '|', '$', '\\', '\t', '`'])
}

/// "Precious, Gift and Blessing": names of a list around one that is known.
fn companions(
    text: &str,
    seed: Range<usize>,
    mut is_new: impl FnMut(&Range<usize>) -> bool,
) -> Vec<Range<usize>> {
    static NEXT: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^(?:, (?:and |et |y |und |e )?| (?:and|et|y|und|e|&|or|ou) |/)(\p{L}{3,})(?:[ ,./?!:;)]|$)").ok()
    });
    static PREVIOUS: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?:^|[ \n(])(\p{L}{3,})(?:, (?:and |et |y |und |e )?| (?:and|et|y|und|e|&|or|ou) |/)$").ok()
    });
    let (Some(next), Some(previous)) = (NEXT.as_ref(), PREVIOUS.as_ref()) else {
        return Vec::new();
    };
    let capital = text[seed.clone()].starts_with(char::is_uppercase);
    let accepts = |value: &str| {
        let lower = value.to_lowercase();
        let same_case = value.starts_with(char::is_uppercase) == capital;
        same_case
            && !is_thing(value, &lower)
            && (is_given(value) || is_family(value) && !is_in_dictionary(&lower))
            && (capital || !is_in_dictionary(&lower))
    };
    let mut found = Vec::new();
    let mut end = seed.end;
    while let Some(word) = next.captures(&text[end..]).and_then(|c| c.get(1)) {
        let range = end + word.start()..end + word.end();
        if !accepts(word.as_str()) || !is_new(&range) {
            break;
        }
        end = range.end;
        found.push(range);
    }
    let mut start = seed.start;
    loop {
        let from = text.ceil_char_boundary(start.saturating_sub(60));
        let Some(word) = previous.captures(&text[from..start]).and_then(|c| c.get(1)) else {
            break;
        };
        let range = from + word.start()..from + word.end();
        if !accepts(word.as_str()) || !is_new(&range) {
            break;
        }
        start = range.start;
        found.push(range);
    }
    found
}

/// "madame pommier", and "Peeters An": two words of the lists of names side by
/// side, one of which is in no dictionary.
fn titled_or_paired(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut last: Option<Range<usize>> = None;
    for word in text.split(|c: char| !c.is_alphabetic() && c != '-' && c != '\'') {
        if word.is_empty() {
            continue;
        }
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let range = start..start + word.len();
        let before = last.replace(range.clone());
        let Some(before) = before.filter(|b| {
            matches!(&text[b.end..start], " " | ". ")
                && is_single(text, b)
                && is_single(text, &range)
        }) else {
            continue;
        };
        let first = &text[before.clone()];
        let (lower, first_lower) = (word.to_lowercase(), first.to_lowercase());
        let title = TITLES.contains(&first_lower.as_str());
        if title && word.starts_with(char::is_lowercase) {
            let name = word.len() >= 3
                && (is_family(word)
                    || is_given(word)
                    || crate::generic::is_surname_word(&lower)
                    || !is_in_dictionary(&lower))
                && !is_thing(word, &lower)
                && !FOLLOWS_TITLE.contains(&lower.as_str());
            if name && !in_code(text, start) {
                found.push(range);
            }
            continue;
        }
        let capitals = |w: &str| {
            w.starts_with(char::is_uppercase)
                && w.chars().skip(1).any(char::is_lowercase)
                && !w.contains('\'')
        };
        if text[before.end..start] != *" " || !capitals(first) || !capitals(word) {
            continue;
        }
        let unknown = |w: &str, lower: &str| w.chars().count() >= 3 && !is_in_dictionary(lower);
        let pair = is_given(first) && is_family(word) || is_family(first) && is_given(word);
        if pair
            && (unknown(first, &first_lower) || unknown(word, &lower))
            && !is_thing(first, &first_lower)
            && !is_thing(word, &lower)
            && !is_large_town(&text[before.start..range.end])
        {
            found.push(before.start..range.end);
        }
    }
    found
}

/// Words that follow a title without being a name.
#[rustfmt::skip]
const FOLLOWS_TITLE: &[&str] = &[
    "le", "la", "les", "the", "is", "est", "has", "said", "and", "et", "ou", "or", "in", "on", "at", "to", "for", "de", "du", "qui", "que", "who", "will", "can", "chez", "pour", "dans", "avec", "please", "call", "called",
    "a", "an", "on", "un", "une", "my", "ma", "mon", "je", "tu", "il", "elle", "vous", "maire", "bonjour", "merci", "appointment", "visit", "office", "note", "notes", "ordered", "says",
];

/// Whether nothing is glued to a word: no path, no field, no identifier.
fn is_single(text: &str, range: &Range<usize>) -> bool {
    let glue = |c: char| {
        c.is_alphanumeric() || matches!(c, '_' | '/' | '\\' | '@' | '$' | '#' | '=' | '(' | ':')
    };
    !text[..range.start].ends_with(|c: char| glue(c) && !matches!(c, '(' | ':'))
        && !text[range.end..].starts_with(glue)
        || text[range.end..].starts_with(": ")
}

/// Labels of a conversation: short words before a colon at the start of lines,
/// at least two of them, one of which comes back.
fn speakers(text: &str) -> Vec<Range<usize>> {
    let mut labels: Vec<(Range<usize>, String)> = Vec::new();
    let mut at = 0;
    let mut groups = Vec::new();
    for line in text.split_inclusive('\n') {
        let label = line
            .split_once(": ")
            .map(|(label, _)| label)
            .filter(|label| {
                (2..=20).contains(&label.chars().count())
                    && label
                        .chars()
                        .all(|c| c.is_alphabetic() || c == ' ' || c == '-')
                    && label.split(' ').count() <= 3
            })
            // "TLS: soft reset"
            .filter(|label| {
                !(label.chars().count() >= 3
                    && crate::names::is_acronym(label, "")
                    && !is_given(label))
            })
            // "Mat : oui", as it is typed in French.
            .map(str::trim_end);
        match label {
            Some(label) => labels.push((at..at + label.len(), label.to_lowercase())),
            None if line.trim().is_empty() => {}
            None => groups.push(std::mem::take(&mut labels)),
        }
        at += line.len();
    }
    groups.push(labels);
    let mut found = Vec::new();
    for group in groups {
        let mut names: Vec<&String> = group.iter().map(|(_, name)| name).collect();
        names.sort();
        let repeated = names.windows(2).any(|pair| pair[0] == pair[1]);
        names.dedup();
        if !repeated || names.len() < 2 {
            continue;
        }
        let is_name = |name: &str| {
            name.split(' ').all(|word| {
                is_given(word) || is_family(word) || !is_in_dictionary(word) && word.len() <= 12
            }) && name
                .split(' ')
                .any(|word| !is_in_dictionary(word) || is_given(word))
                && !is_thing(name, name)
                && !crate::keys::is_shared_account(name)
        };
        let people = names.iter().any(|name| is_name(name));
        for (range, name) in &group {
            // "tj", next to somebody who has a name.
            let initials = name.len() == 2
                && people
                && !matches!(
                    name.as_str(),
                    "me" | "re"
                        | "cc"
                        | "to"
                        | "tu"
                        | "ok"
                        | "id"
                        | "ps"
                        | "nb"
                        | "je"
                        | "qa"
                        | "ai"
                        | "ia"
                );
            if initials || is_name(name) {
                found.push(range.clone());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doubt(text: &str, word: &str, model: usize, person: f32) -> Doubt {
        let start = text.find(word).unwrap();
        Doubt {
            range: start..start + word.len(),
            model,
            probabilities: [person, 0.0, 0.0],
        }
    }

    fn found<'t>(text: &'t str, doubts: &[Doubt]) -> Vec<&'t str> {
        people(text, doubts, &[])
            .into_iter()
            .map(|f| &text[f.range])
            .collect()
    }

    #[test]
    fn a_hint_and_a_known_name_make_a_person() {
        let text = "ask Saoirse before touching Grafana";
        let hints = [
            doubt(text, "Saoirse", 0, 0.2),
            doubt(text, "Grafana", 0, 0.7),
        ];
        assert_eq!(found(text, &hints), ["Saoirse"]);
        let text = "const saoirse = load();";
        assert_eq!(found(text, &[doubt(text, "saoirse", 0, 0.7)]), [""; 0]);
        let text = "it was a grant of money";
        assert_eq!(found(text, &[doubt(text, "grant", 1, 0.4)]), [""; 0]);
    }

    #[test]
    fn two_readings_by_one_model_count_once() {
        let text = "the Zorblat arrived";
        let same = [
            doubt(text, "Zorblat", 0, 0.4),
            doubt(text, "Zorblat", 0, 0.4),
        ];
        assert_eq!(found(text, &same), [""; 0]);
        let other = [
            doubt(text, "Zorblat", 0, 0.4),
            doubt(text, "Zorblat", 1, 0.4),
        ];
        assert_eq!(found(text, &other), ["Zorblat"]);
    }

    #[test]
    fn names_of_a_list_go_together() {
        let text = "Priya, Mireia and Hope are late, the Order is ready";
        assert_eq!(
            found(text, &[doubt(text, "Mireia", 1, 0.6)]),
            ["Mireia", "Hope", "Priya"]
        );
    }

    #[test]
    fn titles_and_pairs_need_no_hint() {
        for (text, value) in [
            ("c'est pour madame fontaine du deuxième", "fontaine"),
            ("call doctor sharma about it", "sharma"),
            ("A2 Janssens An | B2", "Janssens An"),
        ] {
            assert_eq!(found(text, &[]), [value], "{text}");
        }
    }

    #[test]
    fn old_dates_on_the_row_of_a_person_are_births() {
        let dates = |text: &str| {
            let at = text.find("Anna").unwrap_or_default();
            births(text, vec![at + 4]).len()
        };
        assert_eq!(dates("(88, 'Anna', '1971-06-30', 2)"), 1);
        assert_eq!(dates("row = Anna; 30/06/1971;x"), 1);
        assert_eq!(dates("row = Anna; 2024-06-30;x"), 0);
        assert_eq!(dates("row = Anna; created on the old 1999-06-30;x"), 0);
        assert_eq!(dates("row = Anna\n; 1971-06-30;x"), 0);
    }

    #[test]
    fn speakers_are_people() {
        assert_eq!(
            found("lena: up?\nraj: no\nlena: ok", &[]),
            ["lena", "raj", "lena"]
        );
        for text in [
            "error: a\nwarning: b\nerror: c",
            "name: a\ntype: b\nname: c",
            "Agent: a\nCustomer: b\nAgent: c",
            "host: a\nport: b",
            "Please ask the Service Desk or Sales Manager",
            "doctor on call, madame la maire, New York and San Diego",
        ] {
            assert_eq!(found(text, &[]), [""; 0], "{text}");
        }
    }
}
