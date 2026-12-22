//! Numbers that identify one person or one company.

use crate::checksum::{self, digits};
use crate::rule::{any, whole, Rule};

/// Numbers whose check digits prove them, even across a line break.
pub(crate) const CHECKED: &[Rule] = &[Rule {
    name: "French social security number",
    entity: "FR_NIR",
    pattern: r"(?-u:\b)[1-478][ .]?\d{2}[ .]?\d{2}[ .]?(?:\d{2}|2[ABab])[ .]?\d{3}[ .]?\d{3}[ .\-/]{0,3}\d{2}(?-u:\b)",
    check: |m| m.is_whole_number() && checksum::nir(m.value()),
    finds: &[
        ("assuré 2 55 08 14 168 025 38 ok", "2 55 08 14 168 025 38"),
        ("nir=255081416802538", "255081416802538"),
    ],
    ignores: &["2 55 08 14 168 025 39", "x255081416802538"],
}];

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "French social security number, key absent or wrong",
        entity: "FR_NIR",
        pattern: r"(?i)(?-u:\b)(?:nir|s[eé]curit[eé] sociale|n° ?s[eé]cu|num[eé]ro de s[eé]cu|assur[eé]e?|insee)[^\d\n]{0,20}(?P<v>[12][ .]?\d{2}[ .]?\d{2}[ .]?(?:\d{2}|2[AB])[ .]?\d{3}[ .]?\d{3}(?:[ .]?\d{2})?)(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("assurée 1 85 05 78 006 084", "1 85 05 78 006 084")],
        ignores: &["insee 75056"],
    },
    Rule {
        name: "US social security number",
        entity: "US_SSN",
        pattern: r"(?-u:\b)\d{3}-\d{2}-\d{4}(?-u:\b)",
        check: |m| {
            let value = m.value();
            m.is_whole_number() && !value.starts_with("000") && !value.starts_with("666")
        },
        finds: &[("SSN 613-85-1508 on file", "613-85-1508")],
        ignores: &["000-12-3456", "1-613-85-1508-2"],
    },
    Rule {
        name: "US social security number without dashes",
        entity: "US_SSN",
        pattern: r"(?i)(?-u:\b)(?:ssn|social security(?: number| no\.?)?)\s*(?:is|:|=|#)?\s*(?P<v>\d{3}[ .]?\d{2}[ .]?\d{4})(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("ssn: 613851508", "613851508")],
        ignores: &["ssn 12"],
    },
    Rule {
        name: "Danish CPR and dated Nordic numbers",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)(?:0[1-9]|[12]\d|3[01])(?:0[1-9]|1[0-2])\d{2}-[\dA-FHJ-NPR-Y]\d{2}[\dA-FHJ-NPR-Y](?-u:\b)|(?-u:\b)(?:19|20)?\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])[-+]\d{4}(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[
            ("CPR 040885-7310", "040885-7310"),
            ("pnr 19850407-1234", "19850407-1234"),
        ],
        ignores: &["ref 991385-7310", "build 20240601-12"],
    },
    Rule {
        name: "Danish CPR without its dash",
        entity: "NATIONAL_ID",
        pattern: r"(?i)(?-u:\b)cpr(?:[ -]?(?:nr|nummer|number|no))?\.?\s*[:=]?\s*(?P<v>\d{6}[ -]?\d{4})(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("CPR-nummer: 0408857310", "0408857310")],
        ignores: &["cpr 12"],
    },
    Rule {
        name: "UK national insurance number",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)[A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z] ?\d{2} ?\d{2} ?\d{2} ?[A-D](?-u:\b)",
        check: |m| m.is_whole(),
        finds: &[
            ("NI number EA518538A", "EA518538A"),
            ("QQ is wrong, AB 12 34 56 C", "AB 12 34 56 C"),
        ],
        ignores: &["GB123456", "EA518538Z"],
    },
    Rule {
        name: "Spanish DNI and NIE",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)(?:[XYZxyz]-?\d{7}|\d{8})-?[A-Za-z](?-u:\b)",
        check: |m| m.is_whole() && checksum::spanish_dni(m.value()),
        finds: &[
            ("dni 12345678Z", "12345678Z"),
            ("NIE X1234567L", "X1234567L"),
        ],
        ignores: &["12345678A", "20240601T"],
    },
    Rule {
        name: "Belgian national register number",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)\d{2}[. ]?\d{2}[. ]?\d{2}[- ]?\d{3}[. ]?\d{2}(?-u:\b)",
        check: |m| {
            let grouped = m.value().contains(['.', '-', ' ']);
            m.is_whole_number()
                && checksum::belgian_register(&digits(m.value()))
                && (grouped
                    || m.preceded_by(
                        40,
                        &["national", "register", "registre", "rijksregister", "niss"],
                    ))
        },
        finds: &[("registre national 85.07.30-033.28", "85.07.30-033.28")],
        ignores: &["85.07.30-033.29", "timestamp 85073003328"],
    },
    Rule {
        name: "Swiss AHV number",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)756[. ]?\d{4}[. ]?\d{4}[. ]?\d{2}(?-u:\b)",
        check: |m| m.is_whole_number() && checksum::ean13(&digits(m.value())),
        finds: &[("numéro AVS 756.9217.0769.85", "756.9217.0769.85")],
        ignores: &["756.9217.0769.84"],
    },
    Rule {
        name: "Italian codice fiscale",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)[A-Za-z]{6}\d{2}[A-Za-z]\d{2}[A-Za-z]\d{3}[A-Za-z](?-u:\b)",
        check: |m| m.is_whole() && checksum::codice_fiscale(m.value()),
        finds: &[("CF RSSMRA85T10A562S", "RSSMRA85T10A562S")],
        ignores: &["RSSMRA85T10A562T"],
    },
    Rule {
        name: "identity number announced by its name",
        entity: "NATIONAL_ID",
        pattern: concat!(
            r"(?i)(?-u:\b)(?:passport|passeport|reisepass|pasaporte|carte (?:nationale )?d'identit[eé]|cni|permis(?: de conduire)?|driver'?s? licen[cs]e|driving licen[cs]e|national id|identity card|id card",
            r"|num[eé]ro fiscal|tax id|tin|steuer-?id|steuernummer|bsn|dni|nie|avs|ahv|pesel|personnummer|hetu|sin|nhs|medicare|ni|niss|registre national|codice fiscale|matricule)",
            r"(?:\s+(?:number|no\.?|n°|nr\.?|num[eé]ro|is|est|card))*\s*[:=#°]?\s*(?P<v>(?-i:[A-Z0-9]{1,6})(?:[ .-]?(?-i:[A-Z0-9]{2,6})){1,6})(?-u:\b)",
        ),
        check: |m| digits(m.value()).len() >= 5,
        finds: &[
            ("passeport n° 22TO56133", "22TO56133"),
            ("Passport number: X1234567, issued", "X1234567"),
            ("BSN 111222333", "111222333"),
        ],
        ignores: &["passport 2024", "tin can 12345 m"],
    },
    Rule {
        name: "French SIRET and SIREN",
        entity: "COMPANY_ID",
        pattern: r"(?-u:\b)\d{3}[ .]?\d{3}[ .]?\d{3}(?:[ .]?\d{5}|[ .]?\d{2}[ .]?\d{3})?(?-u:\b)",
        check: |m| {
            let digits = digits(m.value());
            let context = m.preceded_by(
                40,
                &["siret", "siren", "rcs", "tva", "immatriculée", "entreprise"],
            );
            m.is_whole_number() && context && (digits.len() == 14 || checksum::luhn(&digits))
        },
        finds: &[
            ("SIRET 732 829 320 00074", "732 829 320 00074"),
            ("SIREN : 732829320", "732829320"),
        ],
        ignores: &["count 732829320", "siren 732829321"],
    },
    Rule {
        name: "European VAT number",
        entity: "COMPANY_ID",
        pattern: r"(?-u:\b)(?:FR ?[0-9A-Z]{2} ?\d{3} ?\d{3} ?\d{3}|(?:ATU|BE0|DE|DK|FI|IT|LU|PT|ES[A-Z]|NL|PL|SE|GB|IE)\d{7,12}[A-Z0-9]{0,3})(?-u:\b)",
        check: |m| {
            m.is_whole()
                && (m.value().starts_with("FR") && checksum::luhn(&digits(&m.value()[4..]))
                    || m.preceded_by(30, &["vat", "tva", "mwst", "ust", "btw", "iva"]))
        },
        finds: &[
            ("TVA FR44732829320", "FR44732829320"),
            ("VAT DE123456789", "DE123456789"),
        ],
        ignores: &["DE123456789 x", "FR44732829321"],
    },
    Rule {
        name: "date of birth in a sentence",
        entity: "DATE_OF_BIRTH",
        pattern: concat!(
            r"(?i)(?-u:\b)(?:n[eé]+(?:\(e\))?e? (?:le|en)|naissance(?: le| :)?|born(?: on| in)?|birthday(?: is)?|date of birth(?: is)?|birth ?date|d\.?o\.?b\.?|geboren(?: am)?|geb\.|f[oø]dt|nacid[oa](?: el)?|nat[oa](?: il)?)\s*[:=]?\s*(?:the |le )?(?P<v>",
            r"\d{4}[-/. ]\d{1,2}[-/. ]\d{1,2}|\d{1,2}[-/. ]\d{1,2}[-/. ]\d{2,4}|\d{1,2}(?:er|st|nd|rd|th)?\.?(?: of| de)?[ -]\p{L}{3,10}\.?,?(?: de)?[ -]\d{4}|\p{L}{3,10}\.? \d{1,2}(?:st|nd|rd|th)?,? \d{4})",
        ),
        check: any,
        finds: &[
            ("Patient né le 13 avril 1986, suivi", "13 avril 1986"),
            ("born on April 16, 1957 in London", "April 16, 1957"),
            ("née le 08/10/1970 à Albi", "08/10/1970"),
            ("DOB 1973-09-05", "1973-09-05"),
        ],
        ignores: &["created on 2024-06-01", "born in 2024"],
    },
    Rule {
        name: "European licence plate",
        entity: "LICENSE_PLATE",
        pattern: r"(?-u:\b)[A-HJ-NP-TV-Z]{2}-\d{3}-[A-HJ-NP-TV-Z]{2}(?-u:\b)",
        check: whole,
        finds: &[("véhicule AB-123-CD garé", "AB-123-CD")],
        ignores: &["XAB-123-CD", "ab-123-cd"],
    },
    Rule {
        name: "Indian licence plate",
        entity: "LICENSE_PLATE",
        pattern: r"(?-u:\b)(?:AP|AR|AS|BR|CG|CH|DD|DL|GA|GJ|HP|HR|JH|JK|KA|KL|LA|LD|MH|ML|MN|MP|MZ|NL|OD|PB|PY|RJ|SK|TN|TR|TS|UK|UP|WB)[ -]?\d{2}[ -]?[A-Z]{1,3}[ -]?\d{4}(?-u:\b)",
        check: whole,
        finds: &[
            ("the cab is KA 03 HN 7716.", "KA 03 HN 7716"),
            ("MH12DE4433", "MH12DE4433"),
        ],
        ignores: &["XMH12DE4433", "TS 12 ms 2024"],
    },
    Rule {
        name: "licence plate in context",
        entity: "LICENSE_PLATE",
        pattern: r"(?i)(?-u:\b)(?:immatricul[eé]+e?s?|plaque|plate|licen[cs]e plate|registration|reg|v[eé]hicule|kennzeichen)(?:\s+(?:number|is|est|no\.?|n°))*\s*[:=]?\s*(?P<v>(?-i:[A-Z]{1,3}[ -]?\d{1,4}[ -]?[A-Z]{0,3}|\d{1,4}[ -][A-Z]{2,3}[ -]\d{2,3}|\d[A-Z]{1,2}\d?[ -]?\d{4}|[A-Z]{2}\d{2}[ -]?[A-Z]{3}))(?-u:\b)",
        check: |m| digits(m.value()).len() >= 2,
        finds: &[
            ("plaque 1234 AB 31", "1234 AB 31"),
            ("immatriculé AB 123 CD", "AB 123 CD"),
            ("truck plate 4AB 1234", "4AB 1234"),
            ("registration is LK19 ZTR", "LK19 ZTR"),
        ],
        ignores: &["plate 5", "registration form"],
    },
    Rule {
        name: "customer and staff references",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?:CLI|CUST|CLIENT|REF|TICKET|EMP|PAT|DOSSIER|CONTRAT|POL)[-_#]?\d{4,}(?-u:\b)",
        check: whole,
        finds: &[
            ("client CLI-004512 relancé", "CLI-004512"),
            ("EMP12345", "EMP12345"),
        ],
        ignores: &["REF-12", "HREF1234"],
    },
    Rule {
        name: "customer number announced by its name",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:client|customer|adh[eé]rent|contrat|contract|policy|dossier|patient|member|membership|employee)\s+(?:id|no\.?|n°|number|num[eé]ro|ref\.?|reference|r[eé]f[eé]rence)\s*[:=#]?\s*(?P<v>(?:[A-Z]{1,5}-?)?\d[\dA-Z-]{3,20})(?-u:\b)",
        check: any,
        finds: &[
            ("dossier n° 2024-00871", "2024-00871"),
            ("policy number HX99120", "HX99120"),
        ],
        ignores: &["client id 42"],
    },
];
