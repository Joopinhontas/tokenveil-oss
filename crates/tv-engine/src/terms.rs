//! Terms declared by the organisation, in every writing.
//!
//! A text and the terms are both read without case, accents nor separators,
//! so that one automaton finds tens of thousands of terms in one pass, and
//! `Maison Trévidel` in `crm_maison_trevidel_orders`. What was dropped is then
//! compared: `nova-lys` is not `Novalys`.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use aho_corasick::AhoCorasick;
use tv_core::{CustomTerms, EngineError, EntityType, Span, TermLayer};

use crate::lexicon;
use crate::technical::{explain, is_known, Piece};
use crate::view::View;

/// Terms shorter than this only match whole words.
const SHORT: usize = 4;
/// An invented word of this length is found inside any other.
const DISTINCT: usize = 6;
/// Terms kept ready, above the few last layers.
const KEPT_TERMS: usize = 200_000;
/// Layers kept whatever their size: a text needs two or three at once.
const LAST_LAYERS: usize = 8;
const KEPT_LAYERS: usize = 1_000;

/// Automatons of the last layers of terms seen.
#[derive(Default)]
pub(crate) struct Compiled {
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    clock: u64,
    layers: HashMap<[u8; 32], Kept>,
}

struct Kept {
    used: u64,
    terms: usize,
    /// Filled outside the lock: others do not wait for a long list.
    layer: Arc<OnceLock<Result<Layer, String>>>,
}

impl Compiled {
    pub(crate) fn find(&self, text: &str, terms: &CustomTerms) -> Result<Vec<Span>, EngineError> {
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let folded = View::folded(text);
        let decoded = folded.decoded();
        let views: Vec<(&View<'_>, Squeezed)> = std::iter::once(&folded)
            .chain(&decoded)
            .map(|view| (view, Squeezed::new(&view.text)))
            .collect();
        let mut spans = Vec::new();
        let layers = terms.layers();
        for (at, terms) in layers.iter().enumerate() {
            if terms.is_empty() {
                continue;
            }
            let layer = self.layer(terms);
            let layer = layer.get_or_init(|| Layer::new(terms));
            let layer = layer
                .as_ref()
                .map_err(|error| EngineError::Detection(error.clone()))?;
            let hidden = |term: &str| layers[at + 1..].iter().any(|above| above.contains(term));
            for (view, squeezed) in &views {
                layer.find(&view.text, squeezed, |range, term, entity| {
                    if hidden(term) {
                        return;
                    }
                    let range = view.origin(range);
                    spans.push(Span {
                        start: range.start,
                        end: range.end,
                        entity: entity.clone(),
                        score: 1.0,
                    });
                });
            }
        }
        Ok(spans)
    }

    fn layer(&self, terms: &TermLayer) -> Arc<OnceLock<Result<Layer, String>>> {
        let digest = terms.digest();
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.clock += 1;
        let used = known.clock;
        if let Some(kept) = known.layers.get_mut(digest) {
            kept.used = used;
            return Arc::clone(&kept.layer);
        }
        let mut held = terms.len() + known.layers.values().map(|kept| kept.terms).sum::<usize>();
        while held > KEPT_TERMS && known.layers.len() >= LAST_LAYERS
            || known.layers.len() >= KEPT_LAYERS
        {
            let oldest = known.layers.iter().min_by_key(|(_, kept)| kept.used);
            let Some((&oldest, _)) = oldest else { break };
            held -= known.layers.remove(&oldest).map_or(0, |kept| kept.terms);
        }
        let layer = Arc::default();
        known.layers.insert(
            *digest,
            Kept {
                used,
                terms: terms.len(),
                layer: Arc::clone(&layer),
            },
        );
        layer
    }
}

struct Layer {
    automaton: AhoCorasick,
    writings: Vec<Writing>,
    terms: Vec<(Box<str>, EntityType)>,
}

/// One way to write a term.
struct Writing {
    term: u32,
    /// Where its words are parted, as offsets into the squeezed term.
    parted: Box<[Parted]>,
    /// The name of a company without its legal form.
    shortened: bool,
}

struct Parted {
    at: u32,
    /// `10.1.2.3` is not `10123`.
    needed: bool,
}

impl Layer {
    fn new(terms: &TermLayer) -> Result<Self, String> {
        let mut patterns = Vec::with_capacity(terms.len());
        let mut layer = Layer {
            automaton: AhoCorasick::new([""; 0]).map_err(|error| error.to_string())?,
            writings: Vec::with_capacity(terms.len()),
            terms: Vec::with_capacity(terms.len()),
        };
        for (term, entity) in terms.iter() {
            // The expressions of an administrator: the server has them.
            if term.starts_with('\0') {
                continue;
            }
            let folded = View::folded(term);
            let mut add = |words: &[&str], shortened: bool| {
                let (pattern, parted) = squeeze_words(&folded.text, words);
                if pattern.iter().any(u8::is_ascii_alphanumeric) || !pattern.is_ascii() {
                    patterns.push(pattern);
                    layer.writings.push(Writing {
                        term: layer.terms.len() as u32,
                        parted,
                        shortened,
                    });
                }
            };
            let words: Vec<&str> = folded
                .text
                .split(is_separator)
                .filter(|word| !word.is_empty())
                .collect();
            add(&words, false);
            if entity.as_str() == "PERSON" && words.len() == 2 {
                add(&[words[1], words[0]], false);
            }
            let form = |word: &&str| is_legal_form(&word.to_lowercase());
            match words.as_slice() {
                [name @ .., last] if !name.is_empty() && form(last) => add(name, true),
                [first, name @ ..] if !name.is_empty() && form(first) => add(name, true),
                _ => {}
            }
            layer.terms.push((term.as_str().into(), entity.clone()));
        }
        layer.automaton = AhoCorasick::builder()
            .build(&patterns)
            .map_err(|_| "too many custom terms".to_owned())?;
        Ok(layer)
    }

    fn find(
        &self,
        text: &str,
        squeezed: &Squeezed,
        mut found: impl FnMut(Range<usize>, &str, &EntityType),
    ) {
        for hit in self.automaton.find_overlapping_iter(&squeezed.bytes) {
            let writing = &self.writings[hit.pattern().as_usize()];
            let Some(range) = squeezed.origin(text, hit.range()) else {
                continue;
            };
            let term = &squeezed.bytes[hit.range()];
            let parts = squeezed.parted(text, hit.range(), &writing.parted);
            if parts && reaches(text, &range, term, writing) {
                let (name, entity) = &self.terms[writing.term as usize];
                found(range, name, entity);
            }
        }
    }
}

/// What a company adds to its name to say what it is in law.
pub(crate) fn is_legal_form(word: &str) -> bool {
    #[rustfmt::skip]
    const FORMS: &[&str] = &[
        "sa", "sas", "sasu", "sarl", "eurl", "sci", "snc", "scop", "ltd", "limited", "inc", "llc", "llp", "plc", "corp", "corporation", "gmbh", "ag", "kg",
        "bv", "nv", "srl", "spa", "oy", "ab", "aps", "kft", "pty", "sl", "lda", "co", "company",
    ];
    FORMS.contains(&word)
}

fn is_separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '_' | '.' | '/' | '\'' | '+')
}

/// Adds a character without its case nor its accents.
fn push_plain(bytes: &mut Vec<u8>, c: char) {
    if c.is_ascii() {
        bytes.push(c.to_ascii_lowercase() as u8);
    } else {
        let mut buffer = [0; 4];
        bytes.extend(lexicon::fold(c.encode_utf8(&mut buffer)).bytes());
    }
}

/// The words of `term` stuck together, and where they were parted.
fn squeeze_words(term: &str, words: &[&str]) -> (Vec<u8>, Box<[Parted]>) {
    let mut bytes = Vec::with_capacity(term.len());
    let mut parted = Vec::new();
    for word in words {
        let digits = bytes.last().is_some_and(u8::is_ascii_digit)
            && word.starts_with(|c: char| c.is_ascii_digit());
        if !bytes.is_empty() {
            parted.push(Parted {
                at: bytes.len() as u32,
                needed: digits && term.contains(['.', '/']),
            });
        }
        for c in word.chars() {
            push_plain(&mut bytes, c);
        }
    }
    (bytes, parted.into())
}

/// A text without case, accents nor separators.
struct Squeezed {
    bytes: Vec<u8>,
    /// Start in the text of the character behind each byte.
    starts: Vec<u32>,
}

impl Squeezed {
    fn new(text: &str) -> Self {
        let mut bytes = Vec::with_capacity(text.len());
        let mut starts = Vec::with_capacity(text.len());
        for (at, c) in text.char_indices() {
            if !is_separator(c) {
                push_plain(&mut bytes, c);
                starts.resize(bytes.len(), at as u32);
            }
        }
        Self { bytes, starts }
    }

    /// Range of the text behind `range`. `None` when it cuts a character.
    fn origin(&self, text: &str, range: Range<usize>) -> Option<Range<usize>> {
        let cut = |at: usize| at > 0 && self.starts.get(at) == self.starts.get(at - 1);
        if cut(range.start) || cut(range.end) && range.end < self.starts.len() {
            return None;
        }
        let last = self.starts[range.end - 1] as usize;
        let last = last + text[last..].chars().next().map_or(0, char::len_utf8);
        Some(self.starts[range.start] as usize..last)
    }

    /// Whether the separators of the text are those between the words.
    fn parted(&self, text: &str, range: Range<usize>, parted: &[Parted]) -> bool {
        let mut parted = parted.iter().peekable();
        for at in range.start + 1..range.end {
            let (before, start) = (self.starts[at - 1] as usize, self.starts[at] as usize);
            let expected = parted.next_if(|part| part.at as usize == at - range.start);
            if before == start {
                continue;
            }
            let mut between = text[before..start].chars();
            let last = between.next();
            let between = between.as_str();
            let fits = match expected {
                None => between.is_empty(),
                Some(part) if between.is_empty() => !part.needed,
                Some(_) => parts_words(between, last, &text[..before]),
            };
            if !fits {
                return false;
            }
        }
        true
    }
}

/// Whether what stands between two words leaves them together: a space, a
/// line, a dash, but not the end of a sentence.
fn parts_words(between: &str, last: Option<char>, before: &str) -> bool {
    let mut marks = between.chars().filter(|c| !c.is_whitespace());
    let Some(mark) = marks.next() else {
        return between.len() <= 12;
    };
    let spaced = between.starts_with(char::is_whitespace) || between.ends_with(char::is_whitespace);
    match mark {
        '-' | '_' => marks.all(|other| other == mark) && between.len() <= 4,
        // "St. Martin"
        '.' if between == ". " => {
            let letters = before.chars().rev().take_while(|c| c.is_alphabetic());
            last.is_some_and(char::is_alphabetic) && letters.count() <= 2
        }
        _ => marks.next().is_none() && !spaced,
    }
}

/// Whether a term found in `range` is the term itself: always as a word or as
/// a part of an identifier, and inside a longer word when the rest is a word
/// of programs (`novalysprod`) or when nothing else is written that way.
fn reaches(text: &str, range: &Range<usize>, term: &[u8], writing: &Writing) -> bool {
    let term = std::str::from_utf8(term).unwrap_or_default();
    let kind = || match writing.parted.is_empty() {
        true => explain(term),
        false => Piece::Unknown,
    };
    if writing.shortened && (term.len() < SHORT || !matches!(kind(), Piece::Unknown | Piece::Name))
    {
        return false;
    }
    let found = &text[range.clone()];
    let (before, after) = (&text[..range.start], &text[range.end..]);
    let left = before.chars().next_back();
    let right = after.chars().next();
    let (first, last) = (found.chars().next(), found.chars().next_back());
    let joins = |a: Option<char>, b: Option<char>| match (a, b) {
        (Some(a), Some(b)) if a.is_alphanumeric() && b.is_alphanumeric() => {
            let camel = a.is_lowercase() && b.is_uppercase();
            let rank = a.is_numeric() != b.is_numeric();
            !camel && (!rank || term.len() < SHORT)
        }
        _ => false,
    };
    let (shut_left, shut_right) = (joins(left, first), joins(last, right));
    if !shut_left && !shut_right {
        return true;
    }
    let digits = |a: Option<char>, b: Option<char>| {
        a.is_some_and(char::is_numeric) && b.is_some_and(char::is_numeric)
    };
    if term.chars().count() < SHORT || digits(left, first) || digits(last, right) {
        return false;
    }
    // Written in one case: a match in base64 is a coincidence.
    let upper = found.chars().filter(|c| c.is_uppercase()).count();
    let lower = found.chars().filter(|c| c.is_lowercase()).count();
    if lower > 0 && upper > writing.parted.len() + 1
        || lower > 0 && upper > 0 && !first.is_some_and(char::is_uppercase)
    {
        return false;
    }
    let start = match shut_left {
        true => letters_before(before),
        false => "",
    };
    let end = match shut_right {
        true => letters_after(after),
        false => "",
    };
    let [start, end] = [start, end].map(lexicon::fold);
    if explain(&format!("{start}{term}{end}")) == Piece::Word {
        return false;
    }
    let software = |rest: &str| rest.is_empty() || rest.len() >= 2 && is_known(rest);
    if software(&start) && software(&end) {
        return true;
    }
    match kind() {
        Piece::Unknown => {
            let word =
                |rest: &str| software(rest) || rest.len() >= 3 && explain(rest) != Piece::Unknown;
            term.len() >= DISTINCT || word(&start) && word(&end)
        }
        // "jmartin", "martindupont"
        Piece::Name => {
            let name =
                |rest: &str| software(rest) || rest.len() >= 4 && explain(rest) == Piece::Name;
            start.len() == 1 && end.is_empty() || name(&start) && name(&end)
        }
        _ => false,
    }
}

/// Letters of the same word just before.
fn letters_before(text: &str) -> &str {
    let mut start = text.len();
    let mut next_is_upper = false;
    for (at, c) in text.char_indices().rev().take(40) {
        if !c.is_alphabetic() || c.is_lowercase() && next_is_upper {
            break;
        }
        next_is_upper = c.is_uppercase();
        start = at;
    }
    &text[start..]
}

/// Letters of the same word just after.
fn letters_after(text: &str) -> &str {
    let mut lower = false;
    let end = text.char_indices().take(40).find(|(_, c)| {
        let cut = !c.is_alphabetic() || lower && c.is_uppercase();
        lower = c.is_lowercase();
        cut
    });
    let whole = || text.char_indices().nth(40).map_or(text.len(), |(at, _)| at);
    &text[..end.map_or_else(whole, |(at, _)| at)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(terms: &[(&str, &str)]) -> CustomTerms {
        let named = terms
            .iter()
            .map(|(term, entity)| ((*term).to_owned(), EntityType::new(*entity).unwrap()));
        named.collect()
    }

    fn found<'a>(text: &'a str, of: &[(&str, &str)]) -> Vec<&'a str> {
        let spans = Compiled::default().find(text, &terms(of)).unwrap();
        spans.iter().map(|s| &text[s.start..s.end]).collect()
    }

    #[test]
    fn a_declared_term_is_found_in_every_writing() {
        let terms = [
            ("Fibrélia", "CLIENT"),
            ("Maison Trévidel", "CLIENT"),
            ("Pierre Martin", "PERSON"),
            ("\0pattern:x", "X"),
        ];
        for (text, hidden) in [
            ("prod-fibrelia-db", "fibrelia"),
            ("crm_fibrelia_orders", "fibrelia"),
            ("fibreliaprod", "fibrelia"),
            ("FIBRELIA_API_URL", "FIBRELIA"),
            ("/srv/fibrelia/a.pdf", "fibrelia"),
            ("FIBRÉLIA", "FIBRÉLIA"),
            ("Fibre\u{301}lia", "Fibre\u{301}lia"),
            ("FibreliaClient", "Fibrelia"),
            ("fibr%C3%A9lia.pdf", "fibr%C3%A9lia"),
            ("crm_maison_trevidel_orders", "maison_trevidel"),
            ("maisontrevidelprod", "maisontrevidel"),
            ("maison-trévidel.example", "maison-trévidel"),
            ("Maison\n  Trévidel", "Maison\n  Trévidel"),
            ("new MaisonTrevidelMapper()", "MaisonTrevidel"),
            ("martin, pierre martin", "pierre martin"),
            ("MARTIN Pierre", "MARTIN Pierre"),
        ] {
            assert_eq!(found(text, &terms), [hidden], "{text}");
        }
        for text in [
            "fibre-lia",
            "fibre. Lia",
            "la maison",
            "la maison. Trévidel",
            "une pierre",
            "M. Martin",
            "pattern:x",
            "aGfibReLiazz",
        ] {
            assert!(found(text, &terms).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_common_term_does_not_reach_inside_other_words() {
        let terms = [
            ("Lune", "PROJECT"),
            ("Anne", "PERSON"),
            ("ACO", "CLIENT"),
            ("4471", "REF"),
            ("10.1.2.3", "IP"),
            ("Orange SA", "CLIENT"),
            ("Wexmoor Ltd", "CLIENT"),
        ];
        for (text, hidden) in [
            ("la lune", "lune"),
            ("lune_prod", "lune"),
            ("luneprod", "lune"),
            ("LUNE2", "LUNE"),
            ("anne-sophie", "anne"),
            ("aco_db", "aco"),
            ("ref4471b", "4471"),
            ("10.1.2.3:80", "10.1.2.3"),
            ("orange-sa", "orange-sa"),
            ("wexmoor-prod", "wexmoor"),
        ] {
            assert_eq!(found(text, &terms), [hidden], "{text}");
        }
        for text in [
            "des lunettes",
            "cette année",
            "acoustic",
            "taco",
            "1447123",
            "10123",
            "une orange",
        ] {
            assert!(found(text, &terms).is_empty(), "{text}");
        }
    }

    #[test]
    fn the_category_of_the_last_layer_wins() {
        let mut of = terms(&[("Fibrélia", "CLIENT"), ("Wexmoor", "CLIENT")]);
        of.extend((0..100).map(|i| (format!("zz{i}zz"), EntityType::new("CLIENT").unwrap())));
        let common = of.clone();
        of.insert("Fibrélia".to_owned(), EntityType::new("MINE").unwrap());
        assert_eq!(of.layers().len(), 2);
        let compiled = Compiled::default();
        let entities = |terms: &CustomTerms| -> Vec<String> {
            let spans = compiled.find("fibrelia wexmoor", terms).unwrap();
            let mut names: Vec<_> = spans.iter().map(|s| s.entity.as_str().to_owned()).collect();
            names.sort();
            names
        };
        assert_eq!(entities(&of), ["CLIENT", "MINE"]);
        assert_eq!(entities(&common), ["CLIENT", "CLIENT"]);
        assert_eq!(compiled.known.lock().unwrap().layers.len(), 2);
    }

    /// `cargo test --release -p tv-engine --lib terms::tests::speed -- --ignored --nocapture`
    #[test]
    #[ignore = "a measure"]
    fn speed() {
        let text = "Bonjour, le déploiement de prod-fibrelia-db a échoué hier soir. ".repeat(32);
        let letters = |mut n: usize| -> String {
            let mut word = String::new();
            for part in ["bra", "cle", "dro", "fin", "gal", "mor", "ten", "vis"]
                .iter()
                .cycle()
            {
                word.push_str(part);
                word.push((b'a' + (n % 26) as u8) as char);
                n /= 26;
                if n == 0 && word.len() > 7 {
                    return word;
                }
            }
            word
        };
        for size in [0, 1_000, 50_000] {
            let mut of: CustomTerms = (0..size)
                .map(|i| match i % 3 {
                    0 => letters(i),
                    1 => format!("Maison {}", letters(i)),
                    _ => format!("{} {}", letters(i), letters(i / 7)),
                })
                .map(|term| (term, EntityType::new("CLIENT").unwrap()))
                .collect();
            let compiled = Compiled::default();
            let timed = |of: &CustomTerms| {
                let start = std::time::Instant::now();
                let spans = compiled.find(&text, &of.clone()).unwrap().len();
                (start.elapsed(), spans)
            };
            let (first, _) = timed(&of);
            let (again, _) = timed(&of);
            of.insert("Fibrélia".to_owned(), EntityType::new("MINE").unwrap());
            let (own, spans) = timed(&of);
            println!("{size}: first {first:?}, again {again:?}, own term {own:?}, {spans} spans");
        }
    }
}
