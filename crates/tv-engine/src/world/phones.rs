//! Phone numbers as they are written inside each country, without `+`.
//!
//! One mechanism for all of them: groups of digits are compared with the ways
//! each country writes its numbers (see `plans.rs`). A library that validates
//! phone numbers does not fit: it accepts any run of digits of a possible
//! length, order numbers included, and the question here is the opposite one.

use std::collections::HashMap;
use std::ops::Range;

use super::plans::{Line, Plan, PLANS};
use crate::rule::contains_word;

/// Distance at which a word announces a number.
const REACH: usize = 48;

const ANNOUNCES: &[&str] = &[
    "tel",
    "tél",
    "telephone",
    "téléphone",
    "téléphoner",
    "phone",
    "phones",
    "mobile",
    "mob",
    "cell",
    "cellphone",
    "cellulaire",
    "cell.",
    "portable",
    "gsm",
    "natel",
    "handy",
    "fax",
    "télécopie",
    "fixe",
    "landline",
    "whatsapp",
    "signal",
    "sms",
    "texto",
    "call",
    "calling",
    "ring",
    "text",
    "dial",
    "reach",
    "reached",
    "hotline",
    "ligne",
    "direct",
    "directe",
    "secrétariat",
    "accueil",
    "hp",
    "switchboard",
    "standard",
    "helpdesk",
    "voicemail",
    "extension",
    "appelle",
    "appeler",
    "appelez",
    "appelle-moi",
    "rappeler",
    "rappelle",
    "rappelez",
    "rappel",
    "joindre",
    "joignable",
    "rejoindre",
    "contacter",
    "contactez",
    "numéro",
    "numero",
    "num",
    "telefon",
    "telefoon",
    "telefoonnummer",
    "telefonnummer",
    "rufnummer",
    "telefono",
    "teléfono",
    "telefone",
    "móvil",
    "telemóvel",
    "ligue",
    "liga",
    "ligar",
    "liga-me",
    "llama",
    "llame",
    "llámame",
    "chiama",
    "chiamami",
    "ring meg",
    "ring mig",
    "mobil",
    "mobiltelefon",
    "dzwoń",
    "zadzwoń",
    "telefonu",
    "휴대폰",
    "전화",
    "手机",
    "电话",
    "טלפון",
    "נייד",
    "bellen",
    "bel",
    "anrufen",
    "cellulare",
    "celular",
    "電話",
    "携帯",
    "هاتف",
    "الهاتف",
    "फ़ोन",
    "फोन",
    "मोबाइल",
];

/// Words that say what a number is when they stand right before it, so that
/// its groups alone do not make it a phone number.
const OTHER_NUMBERS: &[&str] = &[
    "order",
    "commande",
    "invoice",
    "facture",
    "ref",
    "réf",
    "reference",
    "référence",
    "version",
    "sku",
    "isbn",
    "ean",
    "serial",
    "série",
    "serie",
    "lot",
    "batch",
    "build",
    "ticket",
    "timestamp",
    "port",
    "tracking",
    "colis",
    "parcel",
    "part",
    "article",
    "item",
    "model",
    "modèle",
    "bestellung",
    "rechnung",
    "bestelling",
    "factuur",
    "devis",
    "quote",
    "code",
    "case",
    "id",
    "commit",
    "revision",
    "release",
    "license",
    "licence",
    "page",
    "pages",
];

const UNITS: &[&str] = &[
    "€",
    "$",
    "£",
    "%",
    "eur",
    "euro",
    "euros",
    "usd",
    "dollars",
    "chf",
    "francs",
    "fcfa",
    "f cfa",
    "xof",
    "xaf",
    "mad",
    "dh",
    "dhs",
    "dirhams",
    "dinars",
    "dzd",
    "tnd",
    "dt",
    "cad",
    "gbp",
    "inr",
    "rupees",
    "sgd",
    "aud",
    "nzd",
    "zar",
    "rand",
    "kg",
    "km",
    "ms",
    "octets",
    "bytes",
    "habitants",
    "inhabitants",
    "lignes",
    "lines",
    "rows",
    "requests",
    "requêtes",
    "tokens",
    "users",
    "utilisateurs",
    "views",
    "vues",
    "units",
    "chars",
    "characters",
    "caractères",
    "items",
    "people",
    "personnes",
    "installs",
    "sessions",
    "messages",
    "blocks",
    "steps",
    "words",
    "mots",
    "unités",
];

/// What follows a number given before its name: "4155550132 is my cell".
const ANNOUNCED_AFTER: &[&str] = &[
    "is my",
    "is his",
    "is her",
    "is their",
    "is the number",
    "is the phone",
    "c'est mon",
    "est mon",
    "est son",
    "est le numéro",
    "est le portable",
    "(mobile",
    "(cell",
    "(gsm",
    "(portable",
    "(phone",
    "(tel",
    "(tél",
    "(bureau",
    "(office",
    "(home",
    "(work",
    "(natel",
];

struct Group {
    start: usize,
    end: usize,
}

pub(crate) struct Phones {
    /// Ways of writing a number, by the digits in each group.
    shapes: HashMap<Vec<u8>, Vec<(&'static Plan, &'static Line, bool)>>,
}

impl Phones {
    pub(crate) fn new() -> Self {
        let mut shapes: HashMap<_, Vec<_>> = HashMap::new();
        for plan in PLANS {
            for line in plan.lines {
                for groups in line.groups {
                    shapes
                        .entry(groups.to_vec())
                        .or_default()
                        .push((plan, line, false));
                    // Same number after the country code, without its trunk 0.
                    let mut coded = vec![plan.code.len() as u8];
                    let trunk =
                        line.starts.iter().all(|s| s.starts_with('0')) && plan.code != "225";
                    coded.extend(groups.iter().enumerate().filter_map(|(i, n)| {
                        let digits = n - u8::from(trunk && i == 0);
                        (digits > 0).then_some(digits)
                    }));
                    if plan.code.len() > 1 && coded.len() > 2 {
                        shapes.entry(coded).or_default().push((plan, line, true));
                    }
                }
            }
        }
        Self { shapes }
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>)) {
        let mut at = 0;
        while let Some(run) = next_run(text, at) {
            at = run.last().map_or(text.len(), |group| group.end);
            let total: usize = run.iter().map(|group| group.end - group.start).sum();
            if total < 6 {
                continue;
            }
            let mut first = 0;
            while first < run.len() {
                let longest = (first + 7).min(run.len());
                let last = (first + 1..=longest)
                    .rev()
                    .find(|last| self.is_phone(text, &run, first..*last));
                let Some(last) = last else {
                    first += 1;
                    continue;
                };
                found(with_parenthesis(text, run[first].start..run[last - 1].end));
                first = last;
            }
        }
    }

    fn is_phone(&self, text: &str, run: &[Group], range: Range<usize>) -> bool {
        let groups = &run[range.clone()];
        let shape: Vec<u8> = groups
            .iter()
            .map(|group| (group.end - group.start).min(255) as u8)
            .collect();
        let Some(ways) = self.shapes.get(&shape) else {
            return false;
        };
        let (start, end) = (groups[0].start, groups[groups.len() - 1].end);
        if !stands_alone(text, start, end) {
            return false;
        }
        let digits: String = groups.iter().map(|g| &text[g.start..g.end]).collect();
        let mut context = None;
        ways.iter().any(|(plan, line, coded)| {
            let national = match coded {
                false => digits.clone(),
                true => match digits.strip_prefix(plan.code) {
                    Some(rest) if line.starts.iter().all(|s| s.starts_with('0')) => {
                        // The Ivorian 0 belongs to the number.
                        if plan.code == "225" {
                            rest.to_owned()
                        } else {
                            format!("0{rest}")
                        }
                    }
                    Some(rest) => rest.to_owned(),
                    None => return false,
                },
            };
            if !line.starts.iter().any(|s| national.starts_with(s)) {
                return false;
            }
            let context = context.get_or_insert_with(|| Context::of(text, start, end));
            if context.other || context.unit {
                return false;
            }
            if context.phone || context.before.contains_any(plan.places) {
                return true;
            }
            // Without a leading 0, dots make an address or a version, and a
            // neighbour makes a table of figures.
            let crowded = run.len() > range.len() + 1;
            line.alone
                && !crowded
                && (digits.starts_with('0') || !text[start..end].contains(['.', '/']))
        })
    }
}

struct Before(String);

impl Before {
    fn contains_any(&self, words: &[&str]) -> bool {
        words.iter().any(|word| contains_word(&self.0, word))
    }
}

struct Context {
    before: Before,
    phone: bool,
    other: bool,
    unit: bool,
}

impl Context {
    fn of(text: &str, start: usize, end: usize) -> Self {
        let mut from = start.saturating_sub(REACH);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        let line = text[from..start].rsplit('\n').next().unwrap_or_default();
        let before = Before(line.to_lowercase());
        let mut to = (end + 18).min(text.len());
        while !text.is_char_boundary(to) {
            to -= 1;
        }
        let after = text[end..to].to_lowercase();
        let after = after.trim_start_matches([' ', '\u{a0}', '\u{202f}']);
        let unit = UNITS.iter().any(|unit| {
            after.strip_prefix(unit).is_some_and(|rest| {
                !unit.ends_with(char::is_alphabetic) || !rest.starts_with(char::is_alphabetic)
            })
        });
        let other = before
            .0
            .split(|c: char| !c.is_alphanumeric())
            .rfind(|word| {
                !word.is_empty()
                    && !matches!(
                        *word,
                        "n" | "no" | "nr" | "number" | "numéro" | "numero" | "num"
                    )
                    && !matches!(*word, "is" | "est" | "de" | "la")
            })
            .is_some_and(|word| OTHER_NUMBERS.contains(&word));
        let after = after.trim_start_matches([',', ' ']);
        Self {
            phone: before.contains_any(ANNOUNCES)
                || ANNOUNCED_AFTER.iter().any(|words| after.starts_with(words)),
            other,
            unit,
            before,
        }
    }
}

/// The next digits of the text with those that follow after one separator.
fn next_run(text: &str, from: usize) -> Option<Vec<Group>> {
    let bytes = text.as_bytes();
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let mut at = (from..bytes.len()).find(|at| digit(*at))?;
    let mut run = Vec::new();
    loop {
        let start = at;
        while digit(at) {
            at += 1;
        }
        run.push(Group { start, end: at });
        let mut next = at;
        if bytes.get(next) == Some(&b')') {
            next += 1;
        }
        if matches!(bytes.get(next), Some(b' ' | b'.' | b'-' | b'/')) {
            next += 1;
        }
        if next == at || !digit(next) {
            return Some(run);
        }
        at = next;
    }
}

/// Not the inside of a word, of a decimal, of a date with a time or of a path.
fn stands_alone(text: &str, start: usize, end: usize) -> bool {
    let before = &text[..start];
    let before = before.strip_suffix('(').unwrap_or(before);
    let after = &text[end..];
    // Chinese, Japanese and Korean write numbers against words.
    let letter = |c: char| c.is_alphanumeric() && c < '\u{2e80}';
    let glued_left = before.ends_with(|c: char| letter(c) || "_+-./#=,".contains(c));
    let ends_word = |c: char| letter(c) || "_=@".contains(c);
    let mut following = after.chars();
    let glued_right = match following.next() {
        Some('-' | '.' | '/' | ':' | ',') => following.next().is_some_and(|c| c.is_ascii_digit()),
        Some(c) => ends_word(c),
        None => false,
    };
    // `GSM:0470...` and `tel=0470...` are fields, `a=1` and `x-1` are not.
    let field = before.ends_with(['=', ','])
        && before[..before.len() - 1].ends_with(|c: char| c.is_alphabetic() || c == '"');
    (!glued_left || field) && !glued_right
}

fn with_parenthesis(text: &str, range: Range<usize>) -> Range<usize> {
    let open = text[..range.start].ends_with('(') && text[range.clone()].contains(')');
    range.start - usize::from(open)..range.end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phones(text: &str) -> Vec<&str> {
        let mut values = Vec::new();
        Phones::new().find(text, |range| values.push(&text[range]));
        values
    }

    #[test]
    fn national_forms_stand_alone() {
        for number in [
            "02 555 12 34",
            "02/555.12.34",
            "0470/12.34.56",
            "081 22 33 44",
            "022 345 67 89",
            "0661-234567",
            "0550 12 34 56",
            "77 123 45 67",
            "6 71 23 45 67",
            "01632 960 123",
            "(020) 7946 0958",
            "087 123 4567",
            "0412 345 678",
            "(02) 9876 5432",
            "021 345 678",
            "082 123 4567",
            "98765 43210",
            "022 2345 6789",
            "090-1234-5678",
            "1-514-555-0199",
            "32 470 12 34 56",
            "221 77 123 45 67",
        ] {
            let text = format!("Le contact est {number}, merci");
            assert_eq!(phones(&text), [number], "{text}");
        }
    }

    #[test]
    fn short_forms_need_a_word_or_a_place() {
        for (text, number) in [
            ("Natel 0791234567", "0791234567"),
            ("Bureau de Luxembourg : 26 12 34 56", "26 12 34 56"),
            ("GSM: 621 123 456", "621 123 456"),
            ("Tunis, 71 123 456", "71 123 456"),
            ("Please call 9123 4567 tomorrow", "9123 4567"),
            ("reach me on 9876543210", "9876543210"),
            ("4155550132 is her phone", "4155550132"),
            ("621 123 456 (GSM)", "621 123 456"),
            ("電話番号は080-4321-8765です", "080-4321-8765"),
            ("Monaco 93 15 22 22", "93 15 22 22"),
        ] {
            assert_eq!(phones(text), [number], "{text}");
        }
    }

    #[test]
    fn other_numbers_stay() {
        for text in [
            "total 26 123 456 rows",
            "order 0412 345 678 shipped",
            "commande n° 081 22 33 44",
            "at 1734526800 the job",
            "host 77.123.45.67 down",
            "version 6.71.23.45.67",
            "from 2024-12-18 10:30 to",
            "18-12-2024 and 01-02-2024",
            "ids 9123 4567",
            "621 123 456 habitants",
            "77 123 45 67 89 12 33 figures",
            "uuid 0470-1234-5678-9012",
            "price 98765.43210",
            "x0412 345 678",
            "call 12 times",
        ] {
            assert!(phones(text).is_empty(), "{text}: {:?}", phones(text));
        }
    }
}
