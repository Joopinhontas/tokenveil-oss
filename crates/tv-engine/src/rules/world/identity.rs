//! Identity, tax, health and company numbers outside France.
//!
//! A number with a checksum or a shape of its own stands alone. The others
//! need their name before them, and are then masked whatever their checksum.

use super::checksum as key;
use crate::checksum::digits;
use crate::rule::{any, whole, Match, Rule};

const ID: &str = "NATIONAL_ID";
const COMPANY: &str = "COMPANY_ID";

/// A whole number whose key is valid.
macro_rules! keyed {
    ($check:path) => {
        |m: &Match| m.is_whole_number() && $check(m.value())
    };
}

pub(crate) const RULES: &[Rule] = &[
    // Belgium
    Rule {
        name: "Belgian company number",
        entity: COMPANY,
        pattern: r"(?-u:\b)(?:BE[ -]?)?[01]\d{3}([. ]?)\d{3}[. ]?\d{3}(?-u:\b)",
        check: |m| {
            let value = m.value();
            let prefixed = value.starts_with("BE");
            let grouped = value.contains('.');
            m.is_whole_number() && (prefixed || grouped && key::belgian_company(value))
        },
        finds: &[
            ("TVA BE 0403.170.701", "BE 0403.170.701"),
            ("BE0403170701 is active", "BE0403170701"),
            ("numéro 0403.170.701 à la BCE", "0403.170.701"),
        ],
        ignores: &["0403.170.702", "0403170701 rows", "10.403.170.701"],
    },
    Rule {
        name: "Belgian identity card number",
        entity: ID,
        pattern: r"(?-u:\b)\d{3}-\d{7}-\d{2}(?-u:\b)",
        check: keyed!(key::belgian_card),
        finds: &[("carte 591-1234567-53 valable", "591-1234567-53")],
        ignores: &["ref 591-1234567-54"],
    },
    Rule {
        name: "Belgian register number with its usual dots, key wrong",
        entity: ID,
        pattern: r"(?-u:\b)\d{2}\.(?:[024][1-9]|[135][0-2])\.(?:0[1-9]|[12]\d|3[01])-\d{3}[.-]\d{2}(?-u:\b)",
        check: whole,
        finds: &[("dossier 91.03.12-245.67", "91.03.12-245.67")],
        ignores: &["v91.03.12-245.67", "91.03.42-245.67"],
    },
    // Luxembourg
    Rule {
        name: "Luxembourg matricule",
        entity: ID,
        pattern: r"(?-u:\b)(?:1[89]|20)\d{2} ?\d{4} ?\d{3} ?\d{2}(?-u:\b)",
        check: keyed!(key::luxembourg_matricule),
        finds: &[("née, 1893120105732, à Esch", "1893120105732")],
        ignores: &["at 1734526800123 ms", "20241218103000"],
    },
    Rule {
        name: "Luxembourg VAT number",
        entity: COMPANY,
        pattern: r"(?-u:\b)LU ?\d{8}(?-u:\b)",
        check: keyed!(key::luxembourg_vat),
        finds: &[("société LU15027442 à Kirchberg", "LU15027442")],
        ignores: &["LU15027443"],
    },
    Rule {
        name: "trade register of Monaco",
        entity: COMPANY,
        pattern: r"(?-u:\b)\d{2} ?[SP] ?\d{5}(?-u:\b)",
        check: |m| m.is_whole() && (m.value().contains(' ') || m.preceded_by(8, &["rci"])),
        finds: &[("RCI 12 S 05678", "12 S 05678")],
        ignores: &["12S05678"],
    },
    // Switzerland
    Rule {
        name: "Swiss company number",
        entity: COMPANY,
        pattern: r"(?-u:\b)CHE[ -]?\d{3}[. ]?\d{3}[. ]?\d{3}(?: ?(?:MWST|TVA|IVA|HR))?(?-u:\b)",
        check: whole,
        finds: &[
            ("IDE CHE-100.155.212 TVA", "CHE-100.155.212 TVA"),
            ("UID CHE100155212", "CHE100155212"),
        ],
        ignores: &["CHE-12"],
    },
    // Canada
    Rule {
        name: "Canadian social insurance number",
        entity: ID,
        pattern: r"(?-u:\b)\d{3}-\d{3}-\d{3}(?-u:\b)",
        check: keyed!(key::canadian_sin),
        finds: &[("her number 046-454-286 is", "046-454-286")],
        ignores: &["part 046-454-287", "046-454-286-1"],
    },
    Rule {
        name: "Quebec health card",
        entity: ID,
        pattern: r"(?-u:\b)[A-Za-z]{4}[ -]?\d{4}[ -]?\d{4}(?-u:\b)",
        check: |m| {
            let upper = m.value()[..4].chars().all(|c| c.is_ascii_uppercase());
            m.is_whole() && upper && key::ramq(m.value()) && m.value()[..4] != *"DATE"
        },
        finds: &[
            ("Carte RAMQ TREM 8001 1512", "TREM 8001 1512"),
            ("BOUF94511518 expire", "BOUF94511518"),
        ],
        ignores: &["IMEI 8013 1512", "ISBN 9788 1234", "date 2024 1218"],
    },
    Rule {
        name: "Canadian business number with its account",
        entity: COMPANY,
        pattern: r"(?-u:\b)\d{3} ?\d{3} ?\d{3} ?(?:RT|RP|RC|RR|RZ|RM) ?\d{4}(?-u:\b)|(?-u:\b)\d{10} ?TQ ?\d{4}(?-u:\b)",
        check: whole,
        finds: &[
            ("TPS 123456789 RT0001", "123456789 RT0001"),
            ("TVQ 1234567890TQ0001", "1234567890TQ0001"),
        ],
        ignores: &["123456789 RX0001"],
    },
    Rule {
        name: "driving licence of Quebec and Ontario",
        entity: ID,
        pattern: r"(?-u:\b)[A-Z]\d{4}[ -]\d{6}[ -]\d{2}(?-u:\b)|(?-u:\b)[A-Z]\d{4}[ -]\d{5}[ -]\d{5}(?-u:\b)",
        check: whole,
        finds: &[
            ("permis T6512-150180-09", "T6512-150180-09"),
            ("licence J0123-45678-90123", "J0123-45678-90123"),
        ],
        ignores: &["A1234-56"],
    },
    // Maghreb and West Africa
    Rule {
        name: "Tunisian tax number",
        entity: COMPANY,
        pattern: r"(?-u:\b)\d{7}[ /]?[A-Z][ /][ABDNP][ /][CMNPE][ /]\d{3}(?-u:\b)|(?-u:\b)\d{7}[A-Z][ABDNP][CMNPE]\d{3}(?-u:\b)",
        check: whole,
        finds: &[
            ("MF 1234567/A/B/M/000", "1234567/A/B/M/000"),
            ("matricule fiscal 1234567LAM000", "1234567LAM000"),
        ],
        ignores: &["1234567/A"],
    },
    Rule {
        name: "trade register of the OHADA countries",
        entity: COMPANY,
        pattern: r"(?-u:\b)(?:SN|CI|CM|RC|BF|ML|TG|BJ|GA|CG|NE)[-./ ]?[A-Z]{3}[-./ ](?:\d{2}[-./ ])?(?:19|20)\d{2}[-./ ]?[A-Z]\d{0,2}[-./ ]?\d{2,6}(?-u:\b)",
        check: whole,
        finds: &[
            ("RCCM SN-DKR-2015-B-12345", "SN-DKR-2015-B-12345"),
            ("RCCM CI-ABJ-2019-B-04567", "CI-ABJ-2019-B-04567"),
            ("RC/DLA/2012/B/1234 à Douala", "RC/DLA/2012/B/1234"),
        ],
        ignores: &["RC-2015-B"],
    },
    Rule {
        name: "Cameroonian taxpayer number",
        entity: ID,
        pattern: r"(?-u:\b)[MP]\d{12}[A-Z](?-u:\b)",
        check: whole,
        finds: &[("NIU P047812345678K", "P047812345678K")],
        ignores: &["M1234A"],
    },
    // United Kingdom and Ireland
    Rule {
        name: "British NHS number",
        entity: ID,
        pattern: r"(?-u:\b)\d{3}[ -]\d{3}[ -]\d{4}(?-u:\b)",
        check: keyed!(key::nhs),
        finds: &[("patient 943 476 5919", "943 476 5919")],
        ignores: &["943 476 5918"],
    },
    Rule {
        name: "British driving licence",
        entity: ID,
        pattern: r"(?-u:\b)[A-Z][A-Z9]{4}\d[0156]\d[0-3]\d{2}[A-Z9]{2}\d[A-Z]{2}(?: ?\d{2})?(?-u:\b)",
        check: whole,
        finds: &[("licence MORGA657054SM9IJ", "MORGA657054SM9IJ")],
        ignores: &["MORGA999054SM9IJ"],
    },
    Rule {
        name: "British VAT number",
        entity: COMPANY,
        pattern: r"(?-u:\b)(?:GB|XI) ?\d{3} ?\d{4} ?\d{2}(?: ?\d{3})?(?-u:\b)",
        check: whole,
        finds: &[("VAT reg GB 123 4567 89", "GB 123 4567 89")],
        ignores: &["16 GB 123"],
    },
    Rule {
        name: "Irish PPS number",
        entity: ID,
        pattern: r"(?-u:\b)(?:IE ?)?\d{7}[A-W][A-IW]?(?-u:\b)",
        check: keyed!(key::pps),
        finds: &[
            ("PPSN 1234567T", "1234567T"),
            ("her number 1234567FA", "1234567FA"),
            ("VAT IE1234567T", "IE1234567T"),
        ],
        ignores: &["1234567U", "build 1234567MB"],
    },
    // United States
    Rule {
        name: "Medicare beneficiary identifier",
        entity: ID,
        pattern: r"(?-u:\b)[1-9][AC-HJKMNP-RT-Y][AC-HJKMNP-RT-Y0-9]\d-?[AC-HJKMNP-RT-Y][AC-HJKMNP-RT-Y0-9]\d-?[AC-HJKMNP-RT-Y]{2}\d{2}(?-u:\b)",
        check: whole,
        finds: &[("Medicare 1EG4-TE5-MK73", "1EG4-TE5-MK73")],
        ignores: &["1EG4-TE5-MKAA"],
    },
    // Australia and New Zealand
    Rule {
        name: "Australian business number",
        entity: COMPANY,
        pattern: r"(?-u:\b)\d{2} \d{3} \d{3} \d{3}(?-u:\b)",
        check: keyed!(key::australian_abn),
        finds: &[("ABN 83 914 571 673", "83 914 571 673")],
        ignores: &["total 83 914 571 674"],
    },
    Rule {
        name: "Australian Medicare card",
        entity: ID,
        pattern: r"(?-u:\b)\d{4}[ -]\d{5}[ -]\d(?:[ -/]\d)?(?-u:\b)",
        check: keyed!(key::australian_medicare),
        finds: &[("card 2123 45670 1", "2123 45670 1")],
        ignores: &["2123 45671 1", "9123 45670 1"],
    },
    Rule {
        name: "New Zealand IRD number",
        entity: ID,
        pattern: r"(?-u:\b)\d{2,3}-\d{3}-\d{3}(?-u:\b)",
        check: keyed!(key::new_zealand_ird),
        finds: &[("IRD 49-091-850", "49-091-850")],
        ignores: &["49-091-851"],
    },
    // South Africa
    Rule {
        name: "South African identity number",
        entity: ID,
        pattern: r"(?-u:\b)\d{6} ?\d{4} ?\d{3}(?-u:\b)",
        check: |m| {
            let valid = key::south_african_id(m.value());
            m.is_whole_number() && (valid || m.preceded_by(8, &["id"]))
        },
        finds: &[
            ("ID 8001015009087", "8001015009087"),
            ("ID 7711225800086", "7711225800086"),
            ("bearer 800101 5009 087", "800101 5009 087"),
        ],
        ignores: &["8001015009088", "1734526800123"],
    },
    Rule {
        name: "South African company number",
        entity: COMPANY,
        pattern: r"(?-u:\b)(?:19|20)\d{2}/\d{6}/\d{2}(?-u:\b)",
        check: |m| m.is_whole_number() && !m.before(1).ends_with('/'),
        finds: &[("Reg 2012/123456/07", "2012/123456/07")],
        ignores: &["/2012/123456/07", "2012/12/07"],
    },
    // India
    Rule {
        name: "Aadhaar number",
        entity: ID,
        pattern: r"(?-u:\b)[2-9]\d{3}([ -])\d{4}[ -]\d{4}(?-u:\b)",
        check: |m| {
            // A fourth group makes it a payment card.
            m.is_whole_number()
                && key::aadhaar(m.value())
                && !m.after(2).ends_with(|c: char| c.is_ascii_digit())
        },
        finds: &[("his 2341 2341 2346 card", "2341 2341 2346")],
        ignores: &["2341 2341 2347", "4242 4242 4242 4242"],
    },
    Rule {
        name: "Indian tax numbers",
        entity: ID,
        pattern: r"(?-u:\b)(?:\d{2})?[A-Z]{3}[ABCFGHJLPT][A-Z]\d{4}[A-Z](?:[0-9A-Z]Z[0-9A-Z])?(?-u:\b)",
        check: whole,
        finds: &[
            ("PAN ABCPE1234F", "ABCPE1234F"),
            ("GSTIN 27ABCPE1234F1Z5", "27ABCPE1234F1Z5"),
        ],
        ignores: &["ABCDE1234", "ABCXE1234F"],
    },
    Rule {
        name: "Indian company number",
        entity: COMPANY,
        pattern: r"(?-u:\b)[LU]\d{5}[A-Z]{2}(?:19|20)\d{2}[A-Z]{3}\d{6}(?-u:\b)",
        check: whole,
        finds: &[("CIN U72200KA2013PTC097389", "U72200KA2013PTC097389")],
        ignores: &["U72200KA"],
    },
    Rule {
        name: "Indian driving licence and bank branch",
        entity: ID,
        pattern: r"(?-u:\b)[A-Z]{2}[- ]?\d{2}[- ]?(?:19|20)\d{2}[- ]?\d{7}(?-u:\b)",
        check: whole,
        finds: &[("DL MH12 20110012345", "MH12 20110012345")],
        ignores: &["MH12 2011"],
    },
    // Singapore
    Rule {
        name: "Singapore NRIC and FIN",
        entity: ID,
        pattern: r"(?-u:\b)[STFGM]\d{7}[A-Z](?-u:\b)",
        check: |m| m.is_whole() && key::nric(m.value()),
        finds: &[("holder S1234567D", "S1234567D")],
        ignores: &["S1234567E"],
    },
    Rule {
        name: "Singapore entity number",
        entity: COMPANY,
        pattern: r"(?-u:\b)(?:[TSR]\d{2}[A-Z]{2}\d{4}[A-Z]|(?:19|20)\d{7}[A-Z])(?-u:\b)",
        check: whole,
        finds: &[
            ("UEN T08GB0012A", "T08GB0012A"),
            ("UEN 201912345K", "201912345K"),
        ],
        ignores: &["T08GB"],
    },
    // Announced by name, any country
    Rule {
        name: "identity number after its local name",
        entity: ID,
        pattern: concat!(
            r"(?i)(?-u:\b)(?:num[ée]ro (?:de registre )?national|registre national|(?:n[r°]\.? )?national num(?:ber|mer)|rijksregisternummer|rijksregister|insz|inss|nrn|rrn|matricule(?: national)?|carte d'identit[ée](?: nationale)?|identiteitskaart",
            r"|s[ée]curit[ée] sociale|num[ée]ro d'assurance sociale|assurance sociale|social insurance(?: number)?|(?-i:NAS|SIN|AVS|AHV)|(?:num[ée]ro d')?assurance maladie|carte soleil|ramq|ohip|health card|health insurance|phn",
            r"|cnie?|(?-i:CIN)|carte nationale|cnss|cnops|carte chifa|(?-i:NIN|NNI)|num[ée]ro d'identification(?: national[e]?)?|cnps|cmu|carte de r[ée]sident|carte de s[ée]jour|titre de s[ée]jour|r[ée]c[ée]piss[ée]|permis(?: de conduire| [a-z])?",
            r"|national insurance(?: number)?|nino|(?-i:NI)|nhs|chi|utr|unique taxpayer reference|brp|pps[n]?|pps number|personal public service(?: number)?",
            r"|itin|ssn|medicare|medicaid|green card|uscis|alien number|a-number|driver'?s? licen[cs]e|driving licen[cs]e|(?-i:DL) (?:number|no)|licen[cs]e number|state id|passport|passeport|paspoort",
            r"|tfn|tax file(?: number)?|crn|centrelink|ird|nhi|sa id|id number|identity number|identity document|tax reference(?: number)?|income tax(?: number)?",
            r"|aadhaar|aadhar|uidai|pan (?:card|number|no)|voter id|(?-i:EPIC) (?:no|number)|ration card|uan|nric|fin number|(?-i:FIN)|work permit|employment pass)",
            r"[^\p{L}\p{N}](?:(?-i:\p{Ll}[\p{L}'’]{0,14}) ){0,4}(?:\s*(?:number|card|no|n°|nr|num[eé]ro|is|est|le|de|[:=#(.]))*\s*(?P<v>(?-i:[A-Z0-9]{1,15})(?:[ ./-]?(?-i:[A-Z0-9]{0,6}\d[A-Z0-9]{0,6})){0,6})(?-u:\b)",
        ),
        check: |m| {
            let count = digits(m.value()).len();
            let lettered = m.value().len() >= 7 && m.value().starts_with(char::is_alphabetic);
            (5 - usize::from(lettered)..=20).contains(&count) && m.is_whole() && !is_date(m.value())
        },
        finds: &[
            ("rijksregisternummer 85.07.30-033.29", "85.07.30-033.29"),
            ("Mon NAS est le 046 454 287", "046 454 287"),
            ("CIN BK123456", "BK123456"),
            ("CNIE : JC 45678", "JC 45678"),
            ("NIN 109850123456789012", "109850123456789012"),
            ("CNI 1 751 1990 00123", "1 751 1990 00123"),
            ("UTR 12345 67890", "12345 67890"),
            ("TFN 123 456 789", "123 456 789"),
            ("NHI ZZZ0016", "ZZZ0016"),
            ("Permis B n° 12345678", "12345678"),
            ("Permis de conduire belge n° 1098765432", "1098765432"),
            ("Carte d'identité algérienne 204567891", "204567891"),
            ("Aadhaar number is 2345 6789 0124", "2345 6789 0124"),
            ("OHIP 1234-567-890-AB", "1234-567-890"),
        ],
        ignores: &[
            "passport 2024-12-18",
            "NAS 12 To",
            "PAN OS 11.1.4 to 12",
            "UID 1000123",
            "the sin 123456",
            "FIN 2024",
        ],
    },
    Rule {
        name: "company number after its local name",
        entity: COMPANY,
        pattern: concat!(
            r"(?i)(?-u:\b)(?:bce|kbo|num[ée]ro d'entreprise|ondernemingsnummer|rcs luxembourg|r\.c\.s\.(?: luxembourg)?|num[ée]ro ide|company (?:number|no\.?|registration(?: number)?)|registered (?:number|no\.?)|companies house|crn|cro",
            r"|registered in (?:ireland|england(?: and wales)?|scotland|wales|singapore|australia|india)|neq|business number|(?-i:BN|ICE|RC|IF|NIF|NIS|NCC|ACN|ABN|EIN|UEN|GST|TPS|TVQ|QST|HST|NINEA|NZBN|NPI|CC)|identifiant fiscal|patente|registre (?:du|de) commerce|compte contribuable|matricule fiscal|employer identification(?: number)?|federal tax id",
            r"|gst(?: number|in)?|vat(?: reg(?:istration)?)?|tva|btw|mwst|rci|rccm|ninea|ein|abn|acn|uen)",
            r"[^\p{L}\p{N}](?:(?-i:\p{Ll}[\p{L}'’]{0,14}) ){0,4}(?:\s*(?:number|no|n°|nr|num[eé]ro|is|est|[:=#.]))*\s*(?P<v>(?-i:[A-Z0-9]{1,15})(?:[ ./-]?(?-i:[A-Z0-9]{0,6}\d[A-Z0-9]{0,6})){0,5}(?: ?(?-i:[A-Z])(?-u:\b))?)(?-u:\b)",
        ),
        check: |m| {
            let count = digits(m.value()).len();
            (6..=16).contains(&count)
                && m.is_whole()
                && !is_quantity(m)
                && !is_version(m.value())
                && !is_date(m.value())
        },
        finds: &[
            ("ICE 001234567000089", "001234567000089"),
            ("RCS Luxembourg B123456", "B123456"),
            ("NIF de l'entreprise 000916097654321", "000916097654321"),
            ("Company number 01234567", "01234567"),
            ("Registered in Ireland no. 345678", "345678"),
            ("EIN 12-3456789", "12-3456789"),
            ("ACN 004 085 616", "004 085 616"),
            ("NINEA 0012345 2G3", "0012345 2G3"),
            ("NEQ 1143920115", "1143920115"),
        ],
        ignores: &[
            "TVA 20 %",
            "VAT 2024-12-18",
            "TVA 1234,56",
            "TVA sur 1234567 lignes",
        ],
    },
    Rule {
        name: "bank branch after its local name",
        entity: "BANK_ACCOUNT",
        pattern: r"(?i)(?-u:\b)(?:sort code|bsb|ifsc(?: code)?|transit(?: number)?|num[ée]ro de transit|institution(?: number)?|routing(?: number| no\.?)?|aba|account (?:number|no\.?)|num[ée]ro de compte|rib)(?:\s*(?:is|est|:|=|#))*\s*(?P<v>(?-i:[A-Z]{4}0[A-Z0-9]{6}|\d[\d -]{4,28}\d))(?-u:\b)",
        check: any,
        finds: &[
            ("sort code 20-00-00", "20-00-00"),
            ("BSB 062-000", "062-000"),
            ("IFSC: SBIN0001234", "SBIN0001234"),
            ("transit 10001-004", "10001-004"),
        ],
        ignores: &["routing 12", "transit 5 jours"],
    },
];

/// Counted things: "TVA sur 1234567 lignes", "VAT on 1,234,567 EUR".
fn is_quantity(m: &Match) -> bool {
    let after = m.after(14).to_lowercase();
    let after = after.trim_start();
    after.starts_with(['%', '€', '$', '£', '<', '>'])
        || [
            "eur",
            "usd",
            "chf",
            "gbp",
            "fcfa",
            "xof",
            "xaf",
            "mad",
            "dollars",
            "lignes",
            "lines",
            "units",
            "unités",
            "people",
            "personnes",
            "sessions",
            "messages",
            "chars",
            "rows",
            "items",
            "lignes",
            "users",
            "habitants",
            "ms",
            "bytes",
            "octets",
        ]
        .iter()
        .any(|unit| after.starts_with(unit))
}

fn is_version(value: &str) -> bool {
    value.contains('.') && digits(value).len() < 9
}

pub(super) fn is_date(value: &str) -> bool {
    let parts: Vec<&str> = value.split(['-', '/', '.']).collect();
    parts.len() == 3
        && parts.iter().any(|p| p.len() == 4)
        && parts.iter().all(|p| p.len() <= 4)
        && digits(value).len() == 8
}
