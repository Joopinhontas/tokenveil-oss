//! The last pass: every value is widened to its real border.
//!
//! The models and the rules often see a part of a value: one half of `Hollis,
//! Tamika`, the surname of `j.oyelaran`, a street without its number. What is
//! left says who it is as well as the whole. Here the border comes from the
//! text: the cell of a table, quotes, an account, the line of an address.

use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

use crate::columns;
use crate::generic::is_surname_word;
use crate::lexicon::{is_family, is_given};
use crate::names::ADDRESS_WORDS;
use crate::scan::Finding;
use crate::words::is_in_dictionary;

/// Longest cell or quoted text that can be one name, in bytes.
const CELL: usize = 60;

struct Patterns {
    initials_before: Regex,
    initial_after: Regex,
    particle_before: Regex,
    number_before: Regex,
    residence_before: Regex,
    door: Regex,
    place_gap: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        // `J P `, `M.J. `
        initials_before: Regex::new(
            r"(?:^|[^\p{L}\p{N}.'’-])((?:\p{Lu}\.-?){2,3} ?|\p{Lu}\.? \p{Lu}\.? )$",
        )
        .ok()?,
        initial_after: Regex::new(r"^ \p{L}\.").ok()?,
        particle_before: Regex::new(
            r"(?:^|[^\p{L}\p{N}])((?:(?:Ó|Uí|Ní|Nic|Mac|Mc|Van|Von|De|Di|El|Al|Ben|Bin|Le|La|Ter|Ten|van|von|der|den|de|ter|ten|el|al|le|la|bin|ben) ){1,3})$",
        )
        .ok()?,
        number_before: Regex::new(
            r"(?i)(?:^|[,;:|\t\n(]\s*|(?-u:\b)(?:at|to|au|of|from|in|is|du|and|et|le|les|near|no|number|numéro|n°|an?|real address|adresse|address|sister's|son's)[ :]+)((?:no\.? ?|n[°º] ?)?\d{1,4}(?:/\d{1,3})?(?: ?(?:bis|ter|quater|[a-d]))?,? )$",
        )
        .ok()?,
        residence_before: Regex::new(
            r"(?i)(?:^|[^\p{L}\p{N}])((?:r[ée]sidence|immeuble|lotissement|domaine|ch[âa]teau|villa|clos|quartier|cit[ée]|hameau|plot|lot|c/) (?:(?:de|du|des|la|le|les|l') ?){0,2})$",
        )
        .ok()?,
        door: Regex::new(
            r"(?i)^,? (?:(?:apt|appt|appartement|apartment|app|flat|unit|suite|b[âa]t|b[âa]timent|building|block|floor|étage|porte|esc|escalier|bo[iî]te|bte|boîte|bus|box|piso|interno|phase|villa|apto|apartamento|andar|sala|bloco|bloque|puerta|portal|planta|stiege|stock|whg|wohnung|top|hus|lgh|m\.|kv\.)\.? ?(?:n[°º] ?)?[\p{L}\d]{1,4}(?-u:\b)|(?:bajo|\d{1,2}\.?[ºª°]) ?(?:dcha|izda|izq|dto|esq|[a-d](?-u:\b))?\.?)",
        )
        .ok()?,
        place_gap: Regex::new(
            r"(?i)^(?:[,;]? {0,2}| - | (?:de|du|des|de la|de l'|d'|da|do|dos|del|de los|de las|la|le|les|na|an|am|of the|of) ?)$",
        )
        .ok()?,
    })
});

/// Widens the findings of a text, then joins the pieces of one value.
pub(crate) fn complete(text: &str, findings: &mut Vec<Finding>) {
    let Some(patterns) = PATTERNS.as_ref() else {
        return;
    };
    for finding in findings.iter_mut() {
        let range = finding.range.clone();
        if range.is_empty() {
            continue;
        }
        finding.range = match finding.entity {
            "PERSON" => person(patterns, text, range),
            // "benkirane" of `l.benkirane` is read as a town as often as not.
            "LOCATION" => {
                handle(text, &range).unwrap_or_else(|| place(patterns, text, range.clone()))
            }
            "ORGANIZATION" => handle(text, &range).unwrap_or(range),
            "EMAIL_ADDRESS" => mailbox(text, range),
            "IP_ADDRESS" => account(text, range),
            _ => range,
        };
        if matches!(finding.entity, "PERSON" | "LOCATION" | "ORGANIZATION") {
            finding.range.end = with_trade(text, finding.range.end);
        }
    }
    let joined = bridges(patterns, text, findings);
    findings.extend(joined);
    let columns = columns::complete(text, findings);
    findings.extend(columns);
}

/// What companies do, as written after the name of their founder or town.
#[rustfmt::skip]
const TRADES: &[&str] = &[
    "accounting", "advisory", "advisors", "analytics", "antiques", "architects", "architecture", "associates", "auto", "automotive", "bakers", "bakery", "bank", "bar", "barbers", "bistro", "books", "bookshop", "brewery", "brewing", "brothers", "builders", "butchers", "café", "cafe", "capital", "care", "carpentry", "catering", "cellars", "chemicals", "cleaners", "cleaning", "clinic", "coffee", "college", "communications", "company", "construction", "consultants", "consulting", "contractors", "dairy", "dental", "dentistry", "design", "designs", "diagnostics", "distillery", "distribution", "electric", "electrical", "electronics", "energy", "engineering", "enterprises", "estates", "events", "exports", "fabrication", "farm", "farms", "finance", "fisheries", "florist", "flowers", "foods", "foundation", "foundry", "freight", "furniture", "garage", "gardens", "glass", "group", "haulage", "health", "healthcare", "heating", "holdings", "homes", "hospital", "hotel", "imaging", "imports", "industries", "insurance", "interiors", "investments", "jewellers", "joinery", "kitchen", "laboratories", "labs", "landscaping", "laundry", "law", "legal", "logistics", "lumber", "machinery", "management", "manufacturing", "marine", "mechanical", "media", "metals", "motors", "nursery", "opticians", "orthodontics", "orthopedics", "oysters", "painting", "partners", "pharmacy", "photography", "physiotherapy", "plastics", "plumbing", "pottery", "press", "printers", "printing", "productions", "properties", "publishing", "realty", "recruitment", "removals", "rentals", "repairs", "restaurant", "roofing", "salon", "school", "seafood", "security", "services", "shipping", "software", "solicitors", "solutions", "stables", "steel", "storage", "stores", "studio", "studios", "supplies", "supply", "surgery", "surveyors", "systems", "tailors", "technologies", "textiles", "tiling", "timber", "tools", "tours", "towing", "trading", "training", "transport", "travel", "trucking", "trust", "tuning", "upholstery", "ventures", "veterinary", "vets", "vineyards", "welding", "wellness", "wines", "woodworking", "works", "yachts",
    "menuiserie", "maçonnerie", "plomberie", "chauffage", "électricité", "couverture", "charpente", "peinture", "paysage", "paysages", "traiteur", "boulangerie", "boucherie", "charcuterie", "fromagerie", "poissonnerie", "pâtisserie", "chocolatier", "immobilier", "assurances", "conseil", "conseils", "avocats", "notaires", "architectes", "ingénierie", "bâtiment", "carrelage", "carrosserie", "automobiles", "automobile", "coiffure", "optique", "audition", "informatique", "formation", "imprimerie", "édition", "éditions", "voyages", "transports", "déménagements", "nettoyage", "terrassement", "métallerie", "serrurerie", "ébénisterie", "ambulances", "diagnostics", "patrimoine", "vins", "huîtres",
    "gmbh", "bau", "bäckerei", "metzgerei", "tischlerei", "schreinerei", "elektrotechnik", "elektro", "haustechnik", "sanitär", "heizung", "maschinenbau", "metallbau", "holzbau", "spedition", "apotheke", "optik", "immobilien", "versicherungen", "rechtsanwälte", "steuerberatung", "automaten", "logistik", "reisen",
    "construcciones", "transportes", "asesores", "abogados", "inmobiliaria", "seguros", "muebles", "panadería", "talleres", "costruzioni", "trasporti", "impianti", "arredamenti", "assicurazioni", "immobiliare", "ristorante", "panificio", "construções", "advogados", "seguros", "móveis", "padaria",
];

/// `at` after the trade that follows a name: "Ogletree Piano Tuning".
fn with_trade(text: &str, at: usize) -> usize {
    let mut end = at;
    let mut last = at;
    for _ in 0..3 {
        let Some(rest) = text[last..].strip_prefix(' ') else {
            break;
        };
        let word: &str = rest
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or_default();
        if !word.starts_with(char::is_uppercase) || word.len() < 3 {
            break;
        }
        last += 1 + word.len();
        if TRADES.contains(&word.to_lowercase().as_str()) {
            end = last;
        }
    }
    end
}

/// Up to `bytes` of the line on the left of `at`.
fn left(text: &str, at: usize, bytes: usize) -> &str {
    let from = text.ceil_char_boundary(at.saturating_sub(bytes));
    text[from..at].rsplit('\n').next().unwrap_or_default()
}

fn person(patterns: &Patterns, text: &str, range: Range<usize>) -> Range<usize> {
    if let Some(handle) = handle(text, &range) {
        return handle;
    }
    let Range { mut start, mut end } = range.clone();
    let value = &text[range];
    let particle = ["van ", "von ", "de ", "der ", "den ", "el ", "al "];
    let capital = value.starts_with(char::is_uppercase)
        || value.contains(char::is_uppercase) && particle.iter().any(|p| value.starts_with(p));
    if capital {
        for before in [&patterns.particle_before, &patterns.initials_before] {
            let found = before
                .captures(left(text, start, 24))
                .and_then(|c| c.get(1));
            if let Some(found) = found {
                // "chez Le", "de Martin": a lowercase particle alone belongs to the sentence.
                let proper = found.as_str().contains(char::is_uppercase)
                    || matches!(
                        found.as_str(),
                        "van " | "von " | "van der " | "van den " | "ter "
                    );
                if proper {
                    start -= found.len();
                }
            }
        }
    }
    // "M." of "M.J. van der Meer", which the models leave out.
    let initial = |s: &str| {
        let mut c = s.chars();
        c.next().is_some_and(char::is_uppercase) && c.next() == Some('.')
    };
    if initial(&text[start..end]) {
        if let Some(first) = text[..start].char_indices().rev().nth(1) {
            let alone = !text[..first.0].ends_with(char::is_alphanumeric);
            if initial(&text[first.0..start]) && alone {
                start = first.0;
            }
        }
    }
    let last = text[start..end]
        .rsplit([' ', '\u{a0}'])
        .next()
        .unwrap_or_default();
    // "Floc'h": the models stop at the apostrophe.
    if last.starts_with(char::is_uppercase) && last.chars().all(char::is_alphabetic) {
        if let Some(rest) = text[end..].strip_prefix(['\'', '’']) {
            let tail: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
            let english = ["s", "ll", "d", "ve", "re", "m", "t"].contains(&tail.as_str());
            if (1..=8).contains(&tail.chars().count()) && !english {
                end = text.len() - rest.len() + tail.len();
            }
        }
    }
    let single = last.chars().count() == 1 && last.chars().all(char::is_alphabetic);
    if single && text[start..end].contains(' ') && text[end..].starts_with('.') {
        end += 1;
    } else if let Some(letter) = patterns.initial_after.find(&text[end..]) {
        // "olivier k."; "j'ai vu Paul à."
        if !matches!(letter.as_str(), " à." | " y." | " a.") {
            end += letter.len();
        }
    }
    cell(text, &(start..end)).unwrap_or(start..end)
}

/// The account, machine or file around a name found inside it: `j.oyelaran`,
/// `PAR-LT-0432-BENKIRANE`.
fn handle(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let before = text[..range.start].trim_end_matches(part).len();
    let after = text.len() - text[range.end..].trim_start_matches(part).len();
    let whole = before..after;
    if whole == *range || whole.len() > 64 {
        return None;
    }
    let mut value = &text[whole.clone()];
    // The end of a sentence, or of a list.
    let trimmed = value.trim_end_matches(['.', '-', '_']);
    value = trimmed;
    let whole = before..before + value.len();
    if whole.end < range.end || whole.start > range.start || value.contains("..") {
        return None;
    }
    let head = &text[whole.start..range.start];
    let initials = (2..=3).contains(&head.len())
        && head.ends_with(['.', '_', '-'])
        && head[..head.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_lowercase())
        && text[range.clone()]
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'-');
    let machine = !value.bytes().any(|b| b.is_ascii_lowercase())
        && value.contains('-')
        && (value.bytes().any(|b| b.is_ascii_digit()) || value.matches('-').count() >= 2)
        && !value.contains('_');
    (initials || machine).then_some(whole)
}

/// `bounce+r.roe=corp.example@list.example`, read from its middle.
fn mailbox(text: &str, range: Range<usize>) -> Range<usize> {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '=');
    let local = text[..range.start].trim_end_matches(part).len();
    let head = &text[local..range.start];
    match head.ends_with('=') && head.contains(['.', '+']) {
        true => local..range.end,
        false => range,
    }
}

/// `deploy@203.0.113.4`.
fn account(text: &str, range: Range<usize>) -> Range<usize> {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let Some(head) = text[..range.start].strip_suffix('@') else {
        return range;
    };
    let start = head.trim_end_matches(part).len();
    start..range.end
}

/// The whole cell or quoted text around a name, when the rest of it reads as
/// names too: `"Hollis, Tamika"`, `| Nana Bi |`, `"MOKOENA   LERATO"`.
fn cell(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let is_border = |c: char| {
        matches!(
            c,
            '"' | '\''
                | '|'
                | ';'
                | '\t'
                | '\n'
                | '~'
                | '^'
                | '<'
                | '>'
                | '\r'
                | '“'
                | '”'
                | '«'
                | '»'
        )
    };
    let from = text.ceil_char_boundary(range.start.saturating_sub(CELL));
    let to = text.floor_char_boundary((range.end + CELL).min(text.len()));
    let before = text[from..range.start].rfind(is_border);
    let start = match before {
        Some(at) => from + at + text[from + at..].chars().next().map_or(1, char::len_utf8),
        None if from == 0 => 0,
        None => return None,
    };
    let end = match text[range.end..to].find(is_border) {
        Some(at) => range.end + at,
        None if to == text.len() => to,
        None => return None,
    };
    // A line alone is a cell only between marks that open and close it.
    let opened = text[..start].chars().next_back();
    let closed = text[end..].chars().next();
    let mark = |c: Option<char>| c.is_some_and(|c| !matches!(c, '\n' | '\r'));
    let edge = |c: Option<char>| c.is_none_or(|c| matches!(c, '\n' | '\r'));
    if !(mark(opened) && mark(closed)
        || mark(opened) && edge(closed)
        || edge(opened) && mark(closed))
    {
        return None;
    }
    // "l'Escale", "don't"
    if opened == Some('\'') && text[..start - 1].ends_with(char::is_alphanumeric) {
        return None;
    }
    let content = &text[start..end];
    let start = end - content.trim_start().len();
    let end = start + content.trim().len();
    if start > range.start || end < range.end || end - start > CELL {
        return None;
    }
    let reads = |piece: &str| {
        piece
            .split([' ', ',', '&', '.', '-', '’', '\'', '?'])
            .filter(|word| !word.is_empty())
            .all(reads_as_name)
    };
    let sides = [&text[start..range.start], &text[range.end..end]];
    let marks = |piece: &str| {
        piece
            .chars()
            .all(|c| c.is_alphabetic() || " ,&.-’'?".contains(c))
    };
    (sides.iter().all(|side| marks(side) && reads(side)) && !sides.iter().all(|s| s.is_empty()))
        .then_some(start..end)
}

fn reads_as_name(word: &str) -> bool {
    const PARTICLES: &[&str] = &[
        "de", "du", "des", "la", "le", "van", "von", "der", "den", "di", "da", "dos", "el", "al",
        "ben", "bin", "na", "et", "and", "ter", "nana", "mamie", "papi", "papy", "tonton", "tata",
        "auntie", "uncle", "mrs", "mr", "mme", "dr",
    ];
    let lower = word.to_lowercase();
    PARTICLES.contains(&lower.as_str())
        || word.starts_with(char::is_uppercase)
            && (word.chars().count() == 1
                || is_given(word)
                || is_family(word)
                || is_surname_word(&lower)
                || !is_in_dictionary(&lower))
}

fn place(patterns: &Patterns, text: &str, range: Range<usize>) -> Range<usize> {
    let Range { mut start, mut end } = range;
    let digit = |c: char| c.is_ascii_digit();
    if text[start..end].starts_with(digit) {
        start -= ["No. ", "No ", "nº ", "n° ", "no. "]
            .iter()
            .find(|sign| text[..start].ends_with(**sign))
            .map_or(0, |sign| sign.len());
    }
    if text[start..end].starts_with(char::is_uppercase) {
        let residence = patterns.residence_before.captures(left(text, start, 40));
        if let Some(found) = residence.and_then(|c| c.get(1)) {
            start -= found.len();
        }
    }
    if !text[start..end].starts_with(digit) && text[start..end].contains(char::is_alphabetic) {
        let number = patterns.number_before.captures(left(text, start, 40));
        if let Some(found) = number.and_then(|c| c.get(1)) {
            let year = found.as_str().trim().len() == 4 && found.as_str().starts_with(['1', '2']);
            if !year {
                start -= found.len();
            }
        }
    }
    // "No. 27" of `No. 27/3`, "Sacré-Cœur 3, villa" of `villa 9284`.
    let number = |rest: &str| rest.bytes().take_while(u8::is_ascii_digit).count();
    let after = &text[end..];
    if text[start..end].ends_with(digit) {
        if let Some(rest) = after.strip_prefix('/') {
            let digits = number(rest);
            if (1..=4).contains(&digits) && !rest[digits..].starts_with('/') {
                end += 1 + digits;
            }
        }
    } else if let Some(rest) = after.strip_prefix(' ') {
        let digits = number(rest);
        let last = text[start..end]
            .rsplit(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let more = rest[digits..].starts_with(|c: char| c.is_alphanumeric());
        if (1..=5).contains(&digits) && !more && ADDRESS_WORDS.contains(&last.as_str()) {
            end += 1 + digits;
        }
    }
    if is_address(&text[start..end]) {
        for _ in 0..3 {
            let Some(door) = patterns.door.find(&text[end..]) else {
                break;
            };
            end += door.end();
        }
    }
    start..end
}

/// Whether a place has a number or a word of streets: a town alone has none.
fn is_address(place: &str) -> bool {
    place.contains(|c: char| c.is_ascii_digit())
        || place
            .split(|c: char| !c.is_alphabetic())
            .any(|word| ADDRESS_WORDS.contains(&word.to_lowercase().as_str()))
}

/// What joins two findings of one kind into one value: a street and its town,
/// the two halves of a name in a cell.
fn bridges(patterns: &Patterns, text: &str, findings: &[Finding]) -> Vec<Finding> {
    let mut bridges = Vec::new();
    for entity in ["LOCATION", "PERSON", "ORGANIZATION"] {
        let mut ranges: Vec<(Range<usize>, f32)> = findings
            .iter()
            .filter(|finding| finding.entity == entity)
            .map(|finding| (finding.range.clone(), finding.score))
            .collect();
        ranges.sort_by_key(|(range, _)| (range.start, range.end));
        let mut last: Option<(Range<usize>, f32)> = None;
        for (range, score) in ranges {
            if let Some((before, weight)) = &mut last {
                if range.start <= before.end {
                    before.end = before.end.max(range.end);
                    *weight = weight.min(score);
                    continue;
                }
                let gap = &text[before.end..range.start];
                let joins = match entity {
                    "LOCATION" => {
                        patterns.place_gap.is_match(gap)
                            && (is_address(&text[before.clone()])
                                || is_address(&text[range.clone()]))
                    }
                    // `MOKOENA   LERATO` in a file of fixed width
                    "PERSON" => {
                        matches!(gap, "-" | " & ")
                            || (1..30).contains(&gap.len()) && gap.bytes().all(|b| b == b' ')
                    }
                    _ => matches!(gap, " " | " & " | "-"),
                };
                if joins {
                    bridges.push(Finding {
                        range: before.start..range.end,
                        entity,
                        score: weight.min(score),
                    });
                    before.end = range.end;
                    *weight = weight.min(score);
                    continue;
                }
            }
            last = Some((range, score));
        }
    }
    bridges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(text: &str, hits: &[&str], entity: &'static str) -> Vec<String> {
        let mut findings: Vec<Finding> = hits
            .iter()
            .map(|hit| {
                let at = text.find(hit).unwrap();
                Finding {
                    range: at..at + hit.len(),
                    entity,
                    score: 0.9,
                }
            })
            .collect();
        complete(text, &mut findings);
        // The session merges what overlaps.
        findings.sort_by_key(|f| (f.range.start, f.range.end));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for finding in findings {
            match merged
                .last_mut()
                .filter(|last| finding.range.start < last.end)
            {
                Some(last) => last.end = last.end.max(finding.range.end),
                None => merged.push(finding.range),
            }
        }
        merged.into_iter().map(|r| text[r].to_owned()).collect()
    }

    #[test]
    fn a_name_fills_its_cell_its_account_and_its_initials() {
        for (text, hits, value) in [
            (
                "1,\"Hollis, Tamika\",TN",
                &["Hollis", "Tamika"][..],
                "Hollis, Tamika",
            ),
            ("| nuts | Nana Bintou |", &["Bintou"], "Nana Bintou"),
            ("x = \"MOKOENA   LERATO\";", &["LERATO"], "MOKOENA   LERATO"),
            (
                "\"guest\": \"Tamati & Joy Ruatapu\"",
                &["Joy Ruatapu"],
                "Tamati & Joy Ruatapu",
            ),
            ("10.0.0.7 - j.oyelaran [07/Oct", &["oyelaran"], "j.oyelaran"),
            (
                "le poste PAR-LT-0432-BENKIRANE plante",
                &["BENKIRANE"],
                "PAR-LT-0432-BENKIRANE",
            ),
            ("vu Lecomte R., entré hier", &["Lecomte R"], "Lecomte R."),
            (
                "name on card J P MCALLISTER, ok",
                &["MCALLISTER"],
                "J P MCALLISTER",
            ),
            (
                "« M.J. van der Heijden », ok",
                &["van der Heijden"],
                "M.J. van der Heijden",
            ),
            ("under Ó Conaill, with", &["Conaill"], "Ó Conaill"),
        ] {
            assert_eq!(whole(text, hits, "PERSON"), [value], "{text}");
        }
    }

    #[test]
    fn a_name_takes_nothing_of_the_sentence() {
        for (text, hit) in [
            ("\"Manager Claire\"", "Claire"),
            ("la famille de Martin signe", "Martin"),
            ("merci Claire. Demain", "Claire"),
            ("on a vu Paul à. Lyon", "Paul"),
            ("l'ami d'Anna | total", "Anna"),
            ("ask Lebrun-san or x.y", "Lebrun"),
        ] {
            assert_eq!(whole(text, &[hit], "PERSON"), [hit], "{text}");
        }
        assert_eq!(
            whole(
                "Priya, Mireia et Jean",
                &["Priya", "Mireia", "Jean"],
                "PERSON"
            ),
            ["Priya", "Mireia", "Jean"]
        );
    }

    #[test]
    fn an_address_is_one_value() {
        for (text, hits, value) in [
            (
                "at her sister's, 12 Sráid na Mara, until",
                &["Sráid na Mara"][..],
                "12 Sráid na Mara",
            ),
            (
                "du 36 chaussée de Ninove est",
                &["36 chaussée", "Ninove"],
                "36 chaussée de Ninove",
            ),
            (
                "at No. 27/3, 4th Cross, Malleswaram.",
                &["27/3", "4th Cross", "Malleswaram"],
                "No. 27/3, 4th Cross, Malleswaram",
            ),
            (
                "il habite résidence Les Acacias, bât. D, appt 44.",
                &["Les Acacias"],
                "résidence Les Acacias, bât. D, appt 44",
            ),
            ("at 412 Pinecrest. Survey", &["Pinecrest"], "412 Pinecrest"),
        ] {
            assert_eq!(whole(text, hits, "LOCATION"), [value], "{text}");
        }
        assert_eq!(
            whole("de Lyon, Nantes", &["Lyon", "Nantes"], "LOCATION"),
            ["Lyon", "Nantes"]
        );
        assert_eq!(whole("en 2024 Lyon", &["Lyon"], "LOCATION"), ["Lyon"]);
    }

    #[test]
    fn accounts_keep_their_machine() {
        assert_eq!(
            whole("\"deploy@203.0.113.4\"", &["203.0.113.4"], "IP_ADDRESS"),
            ["deploy@203.0.113.4"]
        );
        assert_eq!(
            whole(
                "<bounce+r.roe=corp.example@list.example>",
                &["corp.example@list.example"],
                "EMAIL_ADDRESS"
            ),
            ["bounce+r.roe=corp.example@list.example"]
        );
    }

    #[test]
    fn the_trade_belongs_to_the_name() {
        for (text, name, whole) in [
            (
                "Business: Ogletree Piano Tuning, since",
                "Ogletree",
                "Ogletree Piano Tuning",
            ),
            (
                "chez Vasseur Menuiserie à Lyon",
                "Vasseur",
                "Vasseur Menuiserie",
            ),
            ("ask Vasseur Monday about it", "Vasseur", "Vasseur"),
            ("ask Vasseur about Tuning", "Vasseur", "Vasseur"),
        ] {
            let at = text.find(name).unwrap();
            assert_eq!(&text[at..with_trade(text, at + name.len())], whole);
        }
    }
}
