//! E-mail addresses, phone numbers, postal addresses and coordinates.

use crate::checksum::digits;
use crate::rule::{any, Match, Rule};

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "e-mail address",
        entity: "EMAIL_ADDRESS",
        pattern: r"(?:^|[^\p{L}\p{N}._%+-])(?P<v>[\p{L}\p{N}_][\p{L}\p{N}._%+'-]*@(?:[\p{L}\p{N}](?:[\p{L}\p{N}-]*[\p{L}\p{N}])?\.)+\p{L}{2,24})",
        check: is_personal_address,
        finds: &[
            (
                "contact jean.dupont+x@acme-corp.fr.",
                "jean.dupont+x@acme-corp.fr",
            ),
            ("<zoé@exemple.fr>", "zoé@exemple.fr"),
            ("a@b.co,c@d.io", "a@b.co"),
        ],
        ignores: &[
            "git clone git@github.com:torvalds/linux.git",
            "npm i @types/node@20.11.5",
            "image@sha256",
            "wg-quick@wg-office.service",
        ],
    },
    Rule {
        name: "e-mail address on a quoted or local form",
        entity: "EMAIL_ADDRESS",
        pattern: r"(?:^|[^A-Za-z0-9._%+-])(?P<v>[A-Za-z0-9._%+-]+@(?:\[\d{1,3}(?:\.\d{1,3}){3}\]|localhost(?-u:\b)))",
        check: |m| !m.value().starts_with("root@") && !m.after(1).starts_with([':', '/']),
        finds: &[("to jdoe@[10.1.2.3] now", "jdoe@[10.1.2.3]")],
        ignores: &["root@localhost", "postgres@localhost:5432"],
    },
    Rule {
        name: "e-mail address spelled out",
        entity: "EMAIL_ADDRESS",
        pattern: concat!(
            r"(?i)(?-u:\b)[a-z0-9][a-z0-9._+-]{1,63}(?: ?[\[({<] ?(?:at|@|arobase|chez) ?[\])}>] ?| (?:at|arobase) )",
            r"[a-z0-9-]{2,63}(?:(?: ?[\[({<] ?(?:dot|\.|point) ?[\])}>] ?| (?:dot|point) |\.)[a-z0-9-]{2,63}){1,4}(?-u:\b)",
        ),
        check: |m| {
            let value = m.value().to_lowercase();
            // "look at example.com" is a sentence: one side has to be spelled.
            let spelled = ["dot", "point", "[", "("].iter().any(|s| value.contains(s));
            let name = value
                .split([' ', '[', '(', '{', '<'])
                .next()
                .unwrap_or_default();
            // "and at what point in the", "arrive at one point to"
            let sentence = !value.contains(['[', '(', '{', '<'])
                && [" in", " to", " at", " is", " it", " de", " no", " me"]
                    .iter()
                    .any(|word| value.ends_with(word));
            !sentence && spelled || name.contains(['.', '_']) && !name.ends_with('.')
        },
        finds: &[
            (
                "mail jean.dupont at acme dot com",
                "jean.dupont at acme dot com",
            ),
            ("j.d [at] acme [dot] fr", "j.d [at] acme [dot] fr"),
            ("zoe (at) acme.fr", "zoe (at) acme.fr"),
        ],
        ignores: &[
            "look at example.com",
            "meet at noon dot",
            "when and at what point in the code",
        ],
    },
    Rule {
        name: "international phone number",
        entity: "PHONE_NUMBER",
        pattern: r"(?:\+|(?-u:\b)00)(?:[1-9]\d{0,2})(?:[ .-]?\(0?\d{0,4}\))?(?:[ .\-/]{0,2}\d{1,5}){2,6}(?-u:\b)",
        check: |m| {
            let number = digits(m.value().trim_start_matches("00"));
            (8..=15).contains(&number.len())
                && !m
                    .before(4)
                    .ends_with(|c: char| c.is_alphanumeric() || "+-.".contains(c))
        },
        finds: &[
            ("joignable au +33 (0)6 14 39 84 41", "+33 (0)6 14 39 84 41"),
            ("phone: +1-621-555-6497.", "+1-621-555-6497"),
            ("call 0049 30 89237698", "0049 30 89237698"),
            ("mobile +447676568818", "+447676568818"),
        ],
        ignores: &[
            "date 2024-06-01T10:00:00+0200",
            "x+12345678",
            "+12 points",
            "0012",
        ],
    },
    Rule {
        name: "French phone number",
        entity: "PHONE_NUMBER",
        pattern: r"(?-u:\b)0[1-9](?:[ .\-/]?\d{2}){4}(?-u:\b)",
        check: |m| m.is_whole_number() && one_separator(m.value()),
        finds: &[
            ("tél. 0664658566", "0664658566"),
            ("rappeler 07.49.75.19.87", "07.49.75.19.87"),
            ("06 14 39 84 41", "06 14 39 84 41"),
        ],
        ignores: &["id 10664658566", "0612 3456", "1.0664658566"],
    },
    Rule {
        name: "German mobile number",
        entity: "PHONE_NUMBER",
        pattern: r"(?-u:\b)01[567]\d[ /-]{1,3}\d{3,4}[ -]?\d{3,5}(?-u:\b)",
        check: |m| m.is_whole_number() && matches!(digits(m.value()).len(), 11 | 12),
        finds: &[
            ("\"value\": \"0171 5566 902\"", "0171 5566 902"),
            ("mobil 0160-4477 8812", "0160-4477 8812"),
        ],
        ignores: &["0171 5566", "ISBN 0171 5566 90213 4"],
    },
    Rule {
        name: "North American phone number",
        entity: "PHONE_NUMBER",
        pattern: r"(?:\([2-9]\d{2}\) ?|(?-u:\b)[2-9]\d{2}[-. ])[2-9]\d{2}[-. ]\d{4}(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[
            ("call (415) 555-2671", "(415) 555-2671"),
            ("415-555-2671 x", "415-555-2671"),
        ],
        ignores: &["123-456-7890", "1.415.555.2671.9"],
    },
    Rule {
        name: "phone number announced by its name",
        entity: "PHONE_NUMBER",
        pattern: r"(?i)(?-u:\b)(?:t[eé]l(?:[eé]phone)?|tel|phone|mobile|portable|cell|gsm|fax|whatsapp|handy|call|appeler?|rappeler?|joindre|joignable)(?:\s+(?:me|au|on|at|is|est|number|num[eé]ro|le))*\s*[.:=]*\s*(?P<v>\(?\+?\d[\d .()\-/]{6,20}\d)(?-u:\b)",
        check: |m| {
            (8..=15).contains(&digits(m.value()).len())
                && !m.value().contains("  ")
                && !is_timestamp(m.value())
        },
        finds: &[
            ("Tel: 020 7946 0958", "020 7946 0958"),
            ("handy 0151 23456789", "0151 23456789"),
        ],
        ignores: &["call 2024-06-01", "phone 12"],
    },
    Rule {
        name: "street address",
        entity: "LOCATION",
        pattern: concat!(
            r"(?i)(?-u:\b)\d{1,4}(?: ?(?:bis|ter|quater|[a-d]))?,? (?:rue|r\.|avenue|av\.?|bd|bld|boulevard|place|pl\.|chemin|ch\.|impasse|all[eé]e|all[eé]es|route|rte|quai|cours|square|passage|villa|sentier|esplanade|faubourg|hameau|lieu-dit|voie|rond-point|r[eé]sidence|traverse|mont[eé]e)",
            r" (?:(?:de|du|des|de la|le|la|les|l'|d')\s?)*(?:[\p{L}\d][\p{L}\d'.-]*(?: (?-i:(?:de|du|des|la|le|les|et|en|sur)(?: |(?-u:\b)))?(?-i:\p{Lu}[\p{L}'-]+|\d{1,4}(?: (?:Mai|Juin|Juillet|Août|Septembre|Novembre|mai|juin|juillet|août|septembre|novembre))?)){0,4})",
        ),
        // "voiture 14, place 62"
        check: |m| {
            let words: Vec<&str> = m.value().split(' ').collect();
            let number = |word: &&&str| word.bytes().all(|b| b.is_ascii_digit());
            words.len() > 3 || !words.last().is_some_and(|last| number(&last))
        },
        finds: &[
            (
                "habite 170 place de la République, 31400 Toulouse",
                "170 place de la République",
            ),
            ("111 avenue Jean Jaurès", "111 avenue Jean Jaurès"),
            ("au 5 bis rue des Lilas ce soir", "5 bis rue des Lilas"),
            ("12 chemin du moulin", "12 chemin du moulin"),
        ],
        ignores: &[
            "voiture 14, place 62",
            "3 routes were added",
            "les 12 places restantes",
        ],
    },
    Rule {
        name: "street address in English",
        entity: "LOCATION",
        pattern: r"(?-u:\b)\d{1,5}[A-Za-z]? (?:(?:[NSEW]\.?|North|South|East|West) )?(?:[A-Z][A-Za-z'.-]+ |\d{1,3}(?:st|nd|rd|th) ){1,4}(?:Street|St|Avenue|Ave|Road|Rd|Boulevard|Blvd|Lane|Ln|Drive|Dr|Court|Ct|Way|Place|Pl|Square|Sq|Terrace|Parkway|Pkwy|Highway|Hwy|Close|Crescent|Gardens|Row|Walk|Broadway)(?-u:\b)\.?(?:,? (?:Apt|Suite|Ste|Unit|Flat|#)\.? ?[A-Z0-9]{1,6})?",
        check: any,
        finds: &[
            ("ship to 868 Baker Street, London", "868 Baker Street"),
            (
                "at 12 W. Oak Ridge Ave, Apt 4B now",
                "12 W. Oak Ridge Ave, Apt 4B",
            ),
        ],
        ignores: &["3 Easy Steps", "Set 12 as the Way"],
    },
    Rule {
        name: "street address in other languages",
        entity: "LOCATION",
        pattern: concat!(
            r"(?:(?-u:\b)\p{Lu}[\p{L}-]*(?:stra(?:ß|ss)e|str\.|weg|platz|gasse|allee|straat|laan|plein|gade|vej|gatan|vägen|katu) \d{1,4} ?[a-z]?(?-u:\b)",
            r"|(?-u:\b)(?:C/|Cl\.|Avda\.?|Ctra\.|Calle|Avenida|Av\.|Plaza|Paseo|Via|Viale|Piazza|Corso|Rua|Praça) (?:(?:de|del|della|di|da|do|dos|la|las|los) )*\p{Lu}[\p{L}'-]+(?: \p{Lu}[\p{L}'-]+){0,3},? (?:n[.º°o]{0,2} ?)?\d{1,4}(?-u:\b))",
        ),
        check: any,
        finds: &[
            ("wohnt Hauptstraße 12, Berlin", "Hauptstraße 12"),
            ("en Calle de Alcalá 45", "Calle de Alcalá 45"),
        ],
        ignores: &["Via email 12"],
    },
    Rule {
        name: "French postal code and city",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:F-)?(?:0[1-9]|[1-8]\d|9[0-58])\d{3} (?:(?:Le|La|Les|Saint|Sainte|St|Ste) )?\p{Lu}[\p{L}'-]+(?:(?:[ -]\p{Lu}[\p{L}'-]+){0,3}? (?:CEDEX|Cedex)(?: \d{1,2}(?-u:\b))?|(?:[ -]\p{Lu}[\p{L}'-]+){0,3})",
        check: |m| {
            let city = m.value().split_once(' ').map_or("", |(_, city)| city);
            m.is_whole()
                && city.len() >= 3
                && (m.before(1).is_empty() || !m.before(1).contains([':', '=', '#', '.']))
        },
        finds: &[
            ("44000 Nantes", "44000 Nantes"),
            ("75011 PARIS CEDEX 11", "75011 PARIS CEDEX 11"),
        ],
        ignores: &["port 31400 is open", "99000 OK"],
    },
    Rule {
        name: "UK postcode",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:[A-PR-UWYZ][A-HK-Y]?\d[A-Z\d]?) \d[ABD-HJLNP-UW-Z]{2}(?-u:\b)",
        check: |m| m.is_whole(),
        finds: &[("London NW1 6XE", "NW1 6XE")],
        ignores: &["A4 paper", "RFC 7231"],
    },
    Rule {
        name: "US city, state and zip code",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:[A-Z][a-z]+ ){0,2}[A-Z][a-z]+, (?:A[KLRZ]|C[AOT]|D[CE]|FL|GA|HI|I[ADLN]|K[SY]|LA|M[ADEINOST]|N[CDEHJMVY]|O[HKR]|PA|RI|S[CD]|T[NX]|UT|V[AT]|W[AIVY]) \d{5}(?:-\d{4})?(?-u:\b)",
        check: any,
        finds: &[("in San Diego, CA 92101 today", "San Diego, CA 92101")],
        ignores: &["Error, OK 12"],
    },
    Rule {
        name: "geographic coordinates",
        entity: "LOCATION",
        pattern: r"[-+]?(?:[1-8]?\d|90)\.\d{4,10}°?(?: ?[NS])?\s?[,;/ ]\s?[-+]?(?:1[0-7]\d|[1-9]?\d|180)\.\d{4,10}°?(?: ?[EW](?-u:\b))?",
        check: |m| m.is_whole_number(),
        finds: &[("position 43.75826, 1.70683 logged", "43.75826, 1.70683")],
        ignores: &["0.12345 and more", "12.4ms, 220.13ms"],
    },
];

/// A package version or a repository address is not a mailbox.
fn is_personal_address(m: &Match) -> bool {
    let value = m.value();
    let Some((name, domain)) = value.split_once('@') else {
        return false;
    };
    let forge = matches!(name, "git" | "hg" | "svn") && m.after(1).starts_with([':', '/']);
    let file = ["png", "jpg", "svg", "js", "css", "webp", "gif"]
        .iter()
        .any(|ext| domain.ends_with(&format!(".{ext}")));
    // `wg-quick@wg0.service`: an instance of a unit of systemd.
    let unit = ["service", "timer", "socket", "target", "mount", "slice"]
        .iter()
        .any(|kind| domain.ends_with(&format!(".{kind}")));
    !forge && !file && !unit
}

fn one_separator(value: &str) -> bool {
    let mut separators = value.chars().filter(|c| !c.is_ascii_digit());
    let first = separators.next();
    separators.all(|c| Some(c) == first)
}

fn is_timestamp(value: &str) -> bool {
    let year = value.get(..5).unwrap_or_default();
    year.starts_with("20") && year.ends_with(['-', '/'])
}
