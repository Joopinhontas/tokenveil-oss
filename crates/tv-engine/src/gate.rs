//! Chooses the passages that the slow model reads.
//!
//! Most of what an agent sends is code, instructions and words of a
//! dictionary, where a third opinion changes nothing. What it may change is
//! around a word that nothing explains, and around a name already found, whose
//! neighbours are often the rest of it.

use std::collections::HashMap;
use std::ops::Range;

use crate::compound::worst;
use crate::cover::Cover;
use crate::lexicon::{is_family, is_given};
use crate::ner::Reading;
use crate::technical::{explain, Piece};

/// How much text to read around a word.
pub(crate) struct Around {
    /// Bytes read on each side, when the line goes that far.
    reach: usize,
    /// The line above is read too when it is shorter than this.
    above: usize,
    /// Passages longer than this are not merged with the next one.
    longest: usize,
}

/// For the models that read everything anyway.
pub(crate) const WIDE: Around = Around {
    reach: 240,
    above: 120,
    longest: usize::MAX,
};

/// For the slow one.
pub(crate) const CLOSE: Around = Around {
    reach: 160,
    above: 0,
    longest: 500,
};

/// Passages closer than this are read together.
const GAP: usize = 80;

/// The same for the quick models: the session finds the other places.
const TIMES_OF_ALL: usize = 4;

/// Words that announce a secret: what follows may be made of plain words.
#[rustfmt::skip]
const SECRETS: &[&str] = &[
    "password", "passwords", "passwd", "pwd", "passphrase", "passphrases", "passcode", "phrase",
    "pin", "combination", "wifi", "mdp", "passe", "digicode", "combinaison", "contraseña", "clave",
    "passwort", "kennwort", "senha", "wachtwoord",
];

/// A run of plain lines shorter than this is read with what is around it.
const HOLE: usize = 300;

/// Times the same word is worth reading: its first places.
const TIMES: usize = 2;

/// Longer words in capitals are names written that way, not acronyms.
const ACRONYM: usize = 4;

/// The passages of `text` that deserve a second reading after `reading`.
pub(crate) fn doubtful(text: &str, reading: &Reading) -> Vec<Range<usize>> {
    let mut seen = Seen::default();
    let mut places: Vec<usize> = reading
        .hits
        .iter()
        .map(|hit| hit.range.clone())
        .filter(|range| seen.is_new(&text[range.clone()]))
        .map(|range| range.start)
        .collect();
    let names = Cover::new(reading.hits.iter().map(|hit| hit.range.clone()));
    places.extend(
        unexplained(text)
            .filter(|range| !names.holds(range))
            .filter(|range| seen.is_new(&text[range.clone()]))
            .map(|range| range.start),
    );
    places.sort_unstable();
    around(text, &places, &CLOSE)
}

/// What the quick models read: everything but long runs of lines where the
/// dictionaries and the programs explain each word, as in the instructions and
/// the code that an agent sends.
pub(crate) fn unplain(text: &str) -> Vec<Range<usize>> {
    let mut passages: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    let mut before = 0;
    let mut last_kept = false;
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for line in text.split_inclusive('\n') {
        let range = at..at + line.len();
        at = range.end;
        let mut kept = announces(line);
        for word in possible(line) {
            let times = seen.entry(word).or_default();
            *times += 1;
            kept |= *times <= TIMES_OF_ALL;
        }
        if kept || last_kept {
            // The line above is read too, and what would leave a short hole.
            let start = if kept { before } else { range.start };
            match passages.last_mut() {
                Some(last) if start <= last.end + HOLE => last.end = range.end,
                _ => passages.push(start..range.end),
            }
        }
        last_kept = kept;
        before = range.start;
    }
    passages
}

fn announces(line: &str) -> bool {
    line.split(|c: char| !c.is_alphabetic())
        .any(|word| SECRETS.contains(&word.to_lowercase().as_str()))
}

/// Words of a line that could be a name, however unlikely.
fn possible(line: &str) -> impl Iterator<Item = &str> {
    let mut opens = true;
    line.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
        .filter_map(move |word| {
            let word = word.trim_matches(['\'', '’']);
            let first = word.chars().next()?;
            let start = word.as_ptr() as usize - line.as_ptr() as usize;
            let end = start + word.len();
            let first_word = std::mem::replace(&mut opens, closes(&line[end..]));
            let opens = first_word || is_after_mark(&line[..start]);
            is_possible(word, first, opens).then_some(word)
        })
}

fn is_possible(word: &str, first: char, opens: bool) -> bool {
    if !first.is_uppercase() && !first.is_lowercase() {
        return word.chars().nth(1).is_some();
    }
    let word = word.rsplit(['\'', '’']).next().unwrap_or(word);
    let lower = word.to_lowercase();
    if lower.chars().count() <= 2 {
        return first.is_uppercase() && !opens;
    }
    if word == lower {
        return explain(&lower) >= Piece::Unknown;
    }
    if crate::generic::is_household(&lower) || crate::generic::is_country(&lower) {
        return false;
    }
    let shouted = word.chars().all(char::is_uppercase);
    if !shouted && word.chars().skip(1).any(char::is_uppercase) {
        return worst(word) >= Piece::Word;
    }
    match explain(&lower) {
        Piece::Word => !opens && !shouted || is_given(&lower) || is_family(&lower),
        why => why >= Piece::Unknown,
    }
}

/// Passages of a text whose words at `changed` were given a capital.
pub(crate) fn capitalised(text: &str, changed: &[usize]) -> Vec<Range<usize>> {
    let mut seen = Seen::default();
    let places: Vec<usize> = changed
        .iter()
        .copied()
        .filter(|at| {
            let end = text[*at..]
                .find(|c: char| !c.is_alphabetic() && c != '-')
                .map_or(text.len(), |i| at + i);
            let word = &text[*at..end];
            let strange = |part: &str| explain(&part.to_lowercase()) >= Piece::Unknown;
            word.split('-').any(strange) && seen.is_new(word)
        })
        .collect();
    around(text, &places, &CLOSE)
}

#[derive(Default)]
struct Seen(HashMap<String, usize>);

impl Seen {
    fn is_new(&mut self, word: &str) -> bool {
        let times_seen = self.0.entry(word.to_lowercase()).or_default();
        *times_seen += 1;
        *times_seen <= TIMES
    }
}

/// Words that could be a name as far as the dictionaries know.
fn unexplained(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = 0;
    text.split_inclusive('\n').flat_map(move |line| {
        let at = from;
        from += line.len();
        let mut opens = true;
        line.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
            .filter_map(move |word| {
                let word = word.trim_matches(['\'', '’']);
                if word.is_empty() {
                    return None;
                }
                let start = at + (word.as_ptr() as usize - line.as_ptr() as usize);
                let range = start..start + word.len();
                let first = std::mem::replace(&mut opens, closes(&text[range.end..]));
                let first = first || is_after_mark(&text[..start]);
                (!is_glued(text, &range) && is_unexplained(word, first)).then_some(range)
            })
    })
}

/// Whether a sentence or a line ends here, so that the next capital says
/// nothing.
fn closes(after: &str) -> bool {
    let next = after.trim_start_matches(['"', ')', '»', '”', '\'', '*', '`']);
    after.starts_with('\n')
        || next.starts_with(['.', '!', '?', ':']) && next[1..].starts_with([' ', '\n'])
}

fn is_after_mark(before: &str) -> bool {
    before
        .trim_end_matches(' ')
        .ends_with(['"', '(', '-', '*', '`', '#', '|'])
}

/// Part of a path, an address, a call or a number.
fn is_glued(text: &str, range: &Range<usize>) -> bool {
    let glue = |c: char| {
        c.is_ascii_digit() || matches!(c, '_' | '/' | '\\' | '@' | '$' | '#' | '%' | '+' | '~')
    };
    let mut after = text[range.end..].chars();
    let next = after.next();
    text[..range.start]
        .chars()
        .next_back()
        .is_some_and(|c| glue(c) || c == '.')
        || next.is_some_and(|c| glue(c) || c == '(')
        || next == Some('.') && after.next().is_some_and(char::is_alphanumeric)
}

/// `opens` when the word starts a sentence. Lowercase words are not for here:
/// the models see nothing in them, see [`capitalised`].
fn is_unexplained(word: &str, opens: bool) -> bool {
    let length = word.chars().count();
    let Some(first) = word.chars().next().filter(|_| length > 1) else {
        return false;
    };
    if !first.is_uppercase() {
        // Scripts without capitals, which the dictionaries do not have.
        return !first.is_lowercase();
    }
    // "d'Aubigny", "l'Oréal".
    let word = word
        .rsplit(['\'', '’'])
        .next()
        .filter(|end| end.chars().nth(1).is_some())
        .unwrap_or(word);
    let lower = word.to_lowercase();
    let shouted = word.chars().all(char::is_uppercase);
    let acronym = shouted && length <= ACRONYM && !is_family(word) && !is_given(word);
    if acronym || crate::generic::is_household(&lower) || crate::evidence::is_thing(word, &lower) {
        return false;
    }
    let mixed = !shouted && word.chars().skip(1).any(char::is_uppercase);
    if mixed {
        return worst(word) >= Piece::Word;
    }
    match explain(&lower) {
        Piece::Word => !opens && !shouted,
        why => why >= Piece::Unknown,
    }
}

/// The line of each place, or what is close to it when the line is long.
/// `places` are in order.
pub(crate) fn around(text: &str, places: &[usize], size: &Around) -> Vec<Range<usize>> {
    let mut passages: Vec<Range<usize>> = Vec::new();
    for at in places {
        let line = text[..*at].rfind('\n').map_or(0, |i| i + 1);
        let above = text[..line.saturating_sub(1)]
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let mut start = if line - above <= size.above {
            above
        } else {
            line
        };
        if at - start > size.reach + size.above {
            let from = text.ceil_char_boundary(at - size.reach);
            start = text[from..*at].find(' ').map_or(from, |i| from + i + 1);
        }
        let mut end = text[*at..].find('\n').map_or(text.len(), |i| at + i);
        if end - at > size.reach {
            let to = text.floor_char_boundary(at + size.reach);
            end = text[*at..to].rfind(' ').map_or(to, |i| at + i);
        }
        match passages
            .last_mut()
            .filter(|last| start <= last.end + GAP && end - last.start <= size.longest)
        {
            Some(last) => last.end = last.end.max(end),
            None => passages.push(start..end),
        }
    }
    passages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ner::{Hit, Name};

    fn words(text: &str) -> Vec<&str> {
        unexplained(text).map(|range| &text[range]).collect()
    }

    fn bounds(passages: &[Range<usize>]) -> Vec<(usize, usize)> {
        passages.iter().map(|p| (p.start, p.end)).collect()
    }

    #[test]
    fn only_what_could_be_a_name_is_read_again() {
        assert_eq!(
            words("Le dossier de Quvenzhané part demain chez Brionnex."),
            ["Quvenzhané", "Brionnex"]
        );
        // A word of a dictionary, with a capital that its place does not ask.
        assert_eq!(words("On en parle avec Olive. Merci"), ["Olive"]);
        assert_eq!(words("报告 王小明"), ["报告", "王小明"]);
        for text in [
            "Use the Read tool before the Edit tool, see README.",
            "let total = count(items) + self.offset; // TODO",
            "Docker, Kubernetes and PostgreSQL run in Paris since Monday.",
            "src/Brionnex/main.rs",
            "- **Note**: the build is broken since yesterday.",
        ] {
            let found = words(text);
            let left = ["Read", "Edit"];
            assert!(found.iter().all(|w| left.contains(w)), "{text}: {found:?}");
        }
    }

    #[test]
    fn long_runs_of_plain_lines_are_not_read() {
        let plain = "the total is the number of items, see `count`.\n".repeat(20);
        assert!(unplain(&plain).is_empty());
        let text = format!("{plain}ask Brionnex about it\n{plain}");
        let line = plain.len();
        let each = plain.len() / 20;
        assert_eq!(
            bounds(&unplain(&text)),
            [(line - each, line + "ask Brionnex about it\n".len() + each)]
        );
        // A first name that is also a word, a script without capitals.
        for name in ["Pierre", "brionnex", "BRIONNEX", "王小明", "xBrionnex"] {
            let text = format!("{plain}{name}\n{plain}");
            assert_eq!(unplain(&text).len(), 1, "{name}");
        }
        // Plain words may be a secret.
        let text = format!("{plain}the door password is the word item\n{plain}");
        assert_eq!(unplain(&text).len(), 1);
        // A word seen everywhere is read at its first places.
        let text = "ask Brionnex about the number of items\n".repeat(60);
        assert!(unplain(&text).iter().map(|p| p.len()).sum::<usize>() < text.len() / 4);
    }

    #[test]
    fn a_name_is_read_at_its_first_places_only() {
        let text = "Brionnex\n".repeat(40) + &"a line of words\n".repeat(40) + "Brionnex\n";
        assert_eq!(bounds(&doubtful(&text, &Reading::default())), [(0, 17)]);
    }

    #[test]
    fn what_stands_next_to_a_known_name_is_read_again() {
        let text = "first line\n\ncontact: ada of the second team\n";
        let hit = Hit {
            range: 21..24,
            name: Name::Person,
            probability: 0.9,
        };
        let reading = Reading {
            hits: vec![hit],
            doubts: Vec::new(),
        };
        assert_eq!(bounds(&doubtful(text, &reading)), [(12, 43)]);
    }

    #[test]
    fn passages_stay_short_and_whole() {
        let line = "mot ".repeat(300);
        let [passage] = &around(&line, &[600], &CLOSE)[..] else {
            panic!("one passage expected");
        };
        assert!(passage.len() <= 2 * CLOSE.reach);
        assert!(line[passage.clone()].starts_with("mot "));
        assert_eq!(bounds(&around("a\nb\nc", &[2], &WIDE)), [(0, 3)]);
    }
}
