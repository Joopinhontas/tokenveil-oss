//! The other places of a name that is certain.
//!
//! When a text says once that Castellane Notaires is a company, `castellane`
//! is its name in `rg-castellane-prod`, `/srv/castellane`, `stcastellanedocs`
//! and `acastellane` too. Only words that nothing else explains spread
//! everywhere: `Atelier Bois` does not make a secret of every `atelier`, only
//! of identifiers where no program would write it.

use std::collections::HashMap;
use std::ops::Range;

use crate::compound::{pieces, RESOURCE};
use crate::cover::Cover;
use crate::lexicon::{fold, is_large_town};
use crate::pattern::Regex;
use crate::scan::{Finding, NOT_SWEPT};
use crate::technical::{explain, is_known, Piece};

/// Certain enough for its words to be looked for.
const CERTAIN: f32 = 0.8;
/// Shorter words are parts of too many others.
const SHORTEST: usize = 5;
/// The same inside a longer word without any sign: `jmarchetti`.
const SHORTEST_GLUED: usize = 6;
/// Names looked for in one text.
const MOST: usize = 400;

/// What companies are, which names none of them, without accents.
#[rustfmt::skip]
const TRADES: &[&str] = &[
    "agence", "agency", "cabinet", "clinic", "clinique", "clinica", "klinik", "pharmacie", "pharmacy", "farmacia", "garage", "boulangerie", "bakery", "brasserie", "brewery",
    "restaurant", "kitchen", "cuisine", "hotel", "notaire", "notaires", "avocat", "avocats", "lawyers", "solicitors", "architecte", "architectes", "architects", "menuiserie",
    "plomberie", "plumbing", "electricite", "librairie", "imprimerie", "printing", "transports", "transport", "logistics", "logistique", "freight", "consulting", "conseil", "advisory",
    "partners", "associates", "associes", "holdings", "holding", "groupe", "gruppe", "industries", "industrie", "solutions", "systems", "services", "foundation", "fondation",
    "association", "school", "ecole", "college", "lycee", "university", "universite", "hospital", "hopital", "insurance", "assurances", "assurance", "mutuelle", "banque", "immobilier",
    "immobiliere", "properties", "realty", "construction", "constructions", "batiment", "atelier", "ateliers", "workshop", "studio", "studios", "dental", "dentaire", "medical",
    "veterinaire", "veterinary", "laboratoire", "laboratoires", "laboratory", "energy", "energie", "energies", "maison", "chateau", "domaine", "ferme", "farms", "winery", "vineyard",
    "boutique", "mairie", "commune", "ville", "centre", "center", "international", "europe", "france", "deutschland", "madame", "monsieur", "docteur", "doctor", "maitre", "junior",
];

/// What each word of a name is worth alone.
#[derive(Clone, Copy, PartialEq)]
enum Word {
    /// Nothing else explains it: it is the name wherever it stands.
    Own,
    /// A word of the dictionary that no program uses.
    Shared,
}

/// Whether a word of a name can be nothing but this name.
pub(crate) fn is_own(word: &str) -> bool {
    let folded = fold(word);
    folded.chars().count() >= SHORTEST
        && folded.chars().all(char::is_alphabetic)
        && explain(&folded) >= Piece::Unknown
        && !is_large_town(&folded)
        && !is_large_town(word)
}

fn worth(word: &str) -> Option<Word> {
    let folded = fold(word);
    if is_own(word) {
        return Some(Word::Own);
    }
    let shared = folded.chars().count() >= SHORTEST
        && folded.chars().all(char::is_alphabetic)
        && explain(&folded) == Piece::Word
        && !is_known(&folded)
        && !TRADES.contains(&folded.as_str())
        && !is_large_town(&folded)
        && !is_large_town(word);
    shared.then_some(Word::Shared)
}

/// Words of the certain people and companies that can be nothing else, with
/// the range and the category of each: the session looks for them in the
/// other texts of the request, in any case.
pub(crate) fn distinct(text: &str, findings: &[Finding]) -> Vec<(Range<usize>, &'static str)> {
    let mut words = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let natural = |finding: &Finding| matches!(finding.entity, "PERSON" | "ORGANIZATION");
    let others = Cover::new(
        findings
            .iter()
            .filter(|finding| !natural(finding))
            .map(|finding| finding.range.clone()),
    );
    for finding in findings {
        if !natural(finding) || finding.score < CERTAIN || finding.range.len() > 120 {
            continue;
        }
        let value = &text[finding.range.clone()];
        for word in value.split(|c: char| !c.is_alphabetic()) {
            if words.len() >= MOST || !word.starts_with(char::is_uppercase) {
                continue;
            }
            let at = finding.range.start + word.as_ptr() as usize - value.as_ptr() as usize;
            let range = at..at + word.len();
            if is_own(word) && !others.touches(&range) && seen.insert(word) {
                words.push((range, finding.entity));
            }
        }
    }
    words
}

/// The identifiers, paths and addresses that hold a word of a certain name.
pub(crate) fn spread(text: &str, findings: &mut Vec<Finding>) {
    let mut words: HashMap<String, (Word, &'static str)> = HashMap::new();
    for finding in findings.iter().filter(|finding| finding.score >= CERTAIN) {
        let value = &text[finding.range.clone()];
        let named = matches!(
            finding.entity,
            "PERSON" | "ORGANIZATION" | "LOCATION" | "HOSTNAME" | "SYSTEM_USER" | "EMAIL_ADDRESS"
        );
        if !named || value.len() > 120 || words.len() >= MOST {
            continue;
        }
        let natural = matches!(finding.entity, "PERSON" | "ORGANIZATION" | "LOCATION");
        let mut add = |piece: &str| {
            if let Some(worth) = worth(piece) {
                // A word that a name explains better is that name.
                let entity = if natural { finding.entity } else { RESOURCE };
                let known = words.entry(fold(piece)).or_insert((worth, entity));
                if worth == Word::Own {
                    known.0 = Word::Own;
                }
                if natural && known.1 == RESOURCE {
                    known.1 = entity;
                }
            }
        };
        match natural {
            // `Le Bihan`, `O'Brien`: as written, not cut at the capitals.
            true => value.split(|c: char| !c.is_alphabetic()).for_each(&mut add),
            false => pieces(value)
                .for_each(|piece| add(piece.trim_end_matches(|c: char| c.is_ascii_digit()))),
        }
    }
    if words.is_empty() {
        return;
    }
    let cover = Cover::new(findings.iter().map(|finding| finding.range.clone()));
    let Some(token) = TOKEN.as_ref() else {
        return;
    };
    for m in token.find_iter(text) {
        let range = m.range();
        let value = m.as_str();
        // `module.clinique_stella.url` is read by its place.
        let code = ["module.", "var.", "local.", "data.", "output."]
            .iter()
            .any(|head| value.starts_with(head));
        if code || cover.holds(&range) {
            continue;
        }
        let composed = value.contains(['-', '_', '.']);
        let mut found = None;
        for piece in pieces(value) {
            let letters = fold(piece.trim_end_matches(|c: char| c.is_ascii_digit()));
            let known = words.get(&letters).copied().or_else(|| {
                let long = letters.len() > SHORTEST_GLUED && explain(&letters) >= Piece::Unknown;
                long.then(|| glued(&letters, &words)).flatten()
            });
            if let Some((worth, entity)) = known {
                if worth == Word::Own || composed && value == value.to_lowercase() {
                    found = Some(entity);
                    break;
                }
            }
        }
        let Some(entity) = found else {
            continue;
        };
        findings.push(Finding {
            range: named_part(text, range, &words),
            entity: if composed || value.contains(|c: char| c.is_ascii_digit()) {
                RESOURCE
            } else {
                entity
            },
            score: NOT_SWEPT,
        });
    }
}

static TOKEN: std::sync::LazyLock<Option<Regex>> =
    std::sync::LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+(?:[-_.][\p{L}\p{N}]+)*").ok());

/// `cgauthier`, `stcastellanedocs`: what is around the name is an initial or a
/// word of programs.
fn glued(
    word: &str,
    words: &HashMap<String, (Word, &'static str)>,
) -> Option<(Word, &'static str)> {
    words
        .iter()
        .filter(|(known, (worth, _))| *worth == Word::Own && known.len() >= SHORTEST_GLUED)
        .find(|(known, _)| {
            word.find(known.as_str()).is_some_and(|at| {
                let sides = [&word[..at], &word[at + known.len()..]];
                sides
                    .iter()
                    .all(|side| side.len() <= 2 || explain(side) <= Piece::Word)
            })
        })
        .map(|(_, known)| *known)
}

/// `scan_elkhoury_contract.pdf`: only the words of the name in a file.
fn named_part(
    text: &str,
    range: Range<usize>,
    words: &HashMap<String, (Word, &'static str)>,
) -> Range<usize> {
    let whole = without_extension(text, range.clone());
    if whole == range {
        return range;
    }
    let mut at = whole.start;
    let mut kept: Option<Range<usize>> = None;
    for part in text[whole.clone()].split(['-', '_', '.']) {
        let place = at..at + part.len();
        at += part.len() + 1;
        let named = pieces(part)
            .any(|piece| words.contains_key(&fold(&piece)) || explain(&piece) >= Piece::Unknown);
        if named {
            kept = Some(kept.map_or(place.start, |kept| kept.start)..place.end);
        }
    }
    kept.unwrap_or(whole)
}

/// The end of a file says what it holds, and stays.
fn without_extension(text: &str, range: Range<usize>) -> Range<usize> {
    let value = &text[range.clone()];
    match value.rsplit_once('.') {
        Some((stem, end)) if crate::compound::is_file(&end.to_lowercase()) && !stem.is_empty() => {
            range.start..range.start + stem.len()
        }
        _ => range,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spread_from(text: &str, name: &str, entity: &'static str) -> Vec<String> {
        let start = text.find(name).unwrap();
        let mut findings = vec![Finding {
            range: start..start + name.len(),
            entity,
            score: 0.95,
        }];
        spread(text, &mut findings);
        findings[1..]
            .iter()
            .map(|f| text[f.range.clone()].to_owned())
            .collect()
    }

    #[test]
    fn a_certain_name_is_found_in_identifiers() {
        assert_eq!(
            spread_from(
                "Pzhqypsán Notaires: rg-pzhqypsan-prod, /srv/pzhqypsan, stpzhqypsandocs, jpzhqypsan, PZHQYPSAN.pdf",
                "Pzhqypsán Notaires",
                "ORGANIZATION"
            ),
            ["rg-pzhqypsan-prod", "pzhqypsan", "stpzhqypsandocs", "jpzhqypsan", "PZHQYPSAN"]
        );
    }

    #[test]
    fn ordinary_words_of_a_name_do_not_spread_to_sentences() {
        assert_eq!(
            spread_from(
                "Kestrel Kitchen: a kestrel flies, kestrel-live is down, kitchen-live too",
                "Kestrel Kitchen",
                "ORGANIZATION"
            ),
            ["kestrel-live"]
        );
        assert!(spread_from("Claire Data: data-prod, claire", "Data", "ORGANIZATION").is_empty());
    }
}
