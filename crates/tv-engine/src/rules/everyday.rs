//! Values of everyday texts that have no field and no checksum: the house
//! behind a name, the answer to a security question, the code of a door, a
//! plate read by a camera.

use crate::lexicon::is_family;
use crate::names::TECHNOLOGY;
use crate::plausible::{is_reference, looks_like_password};
use crate::rule::{any, Rule};
use crate::words::is_in_dictionary;

fn digits(value: &str) -> usize {
    value.bytes().filter(u8::is_ascii_digit).count()
}

fn capitals(value: &str) -> usize {
    value.bytes().filter(u8::is_ascii_uppercase).count()
}

/// Months and parts of books, which a German preposition and a number frame
/// like the name of a street.
#[rustfmt::skip]
const NOT_STREETS: &[&str] = &[
    "Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember", "Jahr", "Kapitel", "Abschnitt", "Artikel", "Schritt", "Raum",
    "Saal", "Gleis", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag",
];

/// Words around a question that protects an account.
#[rustfmt::skip]
const SECURITY_QUESTION: &[&str] = &[
    "question secrète", "question de sécurité", "questions de sécurité", "security question", "secret question", "premier animal", "first pet", "maiden name", "nom de jeune fille", "mot de passe", "password",
];

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "street of another kind",
        entity: "LOCATION",
        pattern: concat!(
            r"(?-u:\b)\d{1,4}(?: ?(?:bis|ter|quater|[a-dA-D]))?,? (?:",
            r"(?i:ruelle|venelle|chauss[ée]e|dr[èe]ve|clos|sente|sentier|cour|mail|parvis|promenade|corniche|rampe|lotissement|cit[ée]|domaine|c[ôo]te|carrefour|all[ée]e|impasse|travers[ée]e?) (?:(?:de la|de|du|des|le|la|les|l'|de l'|d') ?)*\p{Lu}[\p{L}'’-]+(?: (?:(?:de|du|des|la|le|les) )?\p{Lu}[\p{L}'’-]+){0,3}",
            r"|(?:\p{Lu}[\p{L}'’-]+ ){1,3}(?:Tce|Ter|Terr|Cres|Crt|Cl|Gdns|Grv|Pde|Hwy|Rise|Brae|Cct|Esp|Pkwy|Sq|Mews|Wynd|Quay|Wharf|Vale|Cottages|Villas|Hts|Heights|Ridge|Hollow|Loop|Trail|Path|View|Grange|Croft)(?-u:\b)",
            r")",
        ),
        check: any,
        finds: &[
            (
                "au 8 bis venelle du Puits. prévenir",
                "8 bis venelle du Puits",
            ),
            ("w/ her, 1 Assumption Tce, if lost", "1 Assumption Tce"),
            ("pris au 112 drève du Prieuré hier", "112 drève du Prieuré"),
        ],
        ignores: &[
            "2 cours par semaine",
            "4 clos de vote",
            "12 Mountain Trails",
        ],
    },
    Rule {
        name: "residence or house with a name",
        entity: "LOCATION",
        pattern: concat!(
            r"(?:^|[^\p{L}\p{N}])(?P<v>(?i:r[ée]sidence|lotissement|immeuble) (?:(?i:le|la|les|des|du|de la|de) )?\p{Lu}[\p{L}'’-]+(?: \p{Lu}[\p{L}'’-]+){0,2}",
            r"|(?:\p{Lu}\p{Ll}+ ){1,2}(?:Cottage|Farmhouse|Barn|Lodge|Bungalow|Rectory|Vicarage|Crofthouse),? (?:\p{Lu}\p{Ll}+ ){1,2}(?:Lane|Road|Street|Brae|Hill|Green|End|Way|Row))(?-u:\b)",
        ),
        check: any,
        finds: &[
            ("résidence Les Glycines, bât. C", "résidence Les Glycines"),
            (
                "to Rowan Cottage, Mill Brae, not",
                "Rowan Cottage, Mill Brae",
            ),
        ],
        ignores: &["la résidence principale", "Cottage pie"],
    },
    Rule {
        name: "German place with its preposition",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:Am|An der|An den|Auf der|Auf dem|Hinter der|Hinterm|Im|In der|In den|Zum|Zur|Unter den|Vor dem|Beim) (?:\p{Lu}\p{Ll}+ )?\p{Lu}\p{Ll}{2,} \d{1,3} ?[a-z]?(?-u:\b)",
        check: |m| {
            let after = m.after(12).trim_start();
            let thing = m.value().split(' ').any(|word| NOT_STREETS.contains(&word));
            !thing && (after.is_empty() || after.starts_with([',', ';', '.', '\n']))
        },
        finds: &[
            ("Petersen, Hinterm Deich 7a, 25764 Ort", "Hinterm Deich 7a"),
            ("Am Alten Markt 3, 18055", "Am Alten Markt 3"),
        ],
        ignores: &["Im Jahr 12, dann", "Am Montag 3 Leute"],
    },
    Rule {
        name: "flat or unit given by its number",
        entity: "LOCATION",
        pattern: r"(?i)(?-u:\b)(?:unit|apt|apartment|flat|appt|appartement|appart|condo|logement|wohnung|piso)\.?(?: (?:no\.?|n°|number|numéro))? ?#?(?P<v>\d{3,5}[a-z]?)(?-u:\b)",
        check: |m| {
            let mut after = m.after(8).chars();
            !matches!(after.next(), Some('.' | '/' | '-' | '%'))
                || after.next().is_none_or(|c| !c.is_alphanumeric())
        },
        finds: &[
            ("Parminder in unit 1904 has water", "1904"),
            ("appt 312, étage 3", "312"),
        ],
        ignores: &["unit 4 of the book", "units 1904"],
    },
    Rule {
        name: "account of a messaging service",
        entity: "SYSTEM_USER",
        pattern: r"(?i)(?-u:\b)(?:wechat|weixin|telegram|skype|insta(?:gram)?|snap(?:chat)?|discord|kik|psn|xbox|steam|tiktok|viber|line id|signal|twitter)(?: (?:id|handle|user|name|account|compte|pseudo|tag))?(?: ?(?:is|est|c'est|[:=])) ?@?(?P<v>[A-Za-z][A-Za-z0-9._-]{3,30})(?-u:\b)",
        check: |m| {
            m.value()
                .contains(|c: char| c.is_ascii_digit() || matches!(c, '_' | '.'))
                && !m.value().ends_with(['.', '-'])
        },
        finds: &[
            ("his WeChat is wxm_8841.", "wxm_8841"),
            ("insta: lou.mrt99 merci", "lou.mrt99"),
        ],
        ignores: &["Telegram is down", "Steam is slow"],
    },
    Rule {
        name: "value searched in a query",
        entity: "PERSON",
        pattern: r#"(?i)(?-u:\b)i?like\s+(?:lower\(|upper\()?['"]%?(?P<v>\p{L}[\p{L} '’-]{2,40}?)%?['"]"#,
        check: |m| {
            m.value().split([' ', '-']).all(|word| {
                !is_in_dictionary(&word.to_lowercase())
                    || is_family(word) && word.starts_with(char::is_uppercase)
            }) && !TECHNOLOGY.contains(&m.value().to_lowercase().as_str())
        },
        finds: &[
            ("c.nom LIKE 'Guillemot%' AND", "Guillemot"),
            ("where ilike '%dupontel%'", "dupontel"),
        ],
        ignores: &["LIKE '%error%'", "LIKE 'tmp_%'"],
    },
    Rule {
        name: "secret given to a connection",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:new PDO|mysqli_connect|new mysqli|pg_connect|getConnection|createConnection|ftp_login|login|connect)\(\s*(?:["'][^"'\n]*["']|\$?\w+)\s*,\s*(?:["'][^"'\n]*["']\s*,\s*)?["'](?P<v>[^"'\s]{4,60})["']"#,
        check: |m| {
            let value = m.value();
            !is_reference(value)
                && (looks_like_password(value) || value.contains(|c: char| !c.is_alphanumeric()))
                && !value.contains([':', '/', '=', '@', '_', '.'])
                && !value.to_lowercase().starts_with("utf")
        },
        finds: &[
            (
                "new PDO('mysql:host=x;dbname=a', 'asbl', 'moules#frites#77');",
                "moules#frites#77",
            ),
            (
                "mysqli_connect(\"db\", \"app\", \"poule&renard!31\")",
                "poule&renard!31",
            ),
        ],
        ignores: &[
            "new PDO($dsn, $user, $pass)",
            "socket.connect('db.local', 'utf8mb4')",
        ],
    },
    Rule {
        name: "answer to a security question",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:r[ée]ponse|answer|respuesta|antwort|first pet|maiden name|premier animal|animal pr[ée]f[ée]r[ée])(?: secr[èe]te)?(?:,? (?:is|was|c'est|est|es|ist)| ?[:=]|) ?["'«]? ?(?P<v>(?:(?:Mr|Mrs|Mme|M\.) )?(?-i:\p{Lu})[\p{L}'’-]{2,30}(?: (?-i:\p{Lu})[\p{L}'’-]+)?)"#,
        check: |m| {
            let near = format!("{}{}", m.before(200), m.after(80)).to_lowercase();
            !matches!(m.value(), "Yes" | "Non" | "Oui" | "The")
                && SECURITY_QUESTION.iter().any(|word| near.contains(word))
        },
        finds: &[
            (
                "le nom du premier animal, la réponse c'est Biscotte (avec",
                "Biscotte",
            ),
            (
                "Security question answer: first pet = Mr Pickles, PIN",
                "Mr Pickles",
            ),
        ],
        ignores: &["la réponse est Non", "answer: Yes"],
    },
    Rule {
        name: "code received by message",
        entity: "PASSWORD",
        pattern: concat!(
            r"(?i)(?-u:\b)(?:(?:code|codes|otp) (?:sms|otp|re[çc]u|de v[ée]rification|de validation|de confirmation|temporaire|by text|i got|received|[àa] usage unique)",
            r"(?: (?:this morning|ce matin|hier|today|just now|is|est|c'est|par sms))*|(?:verification|security|login|one[- ]time|confirmation) code(?: is)?) ?:? ?(?P<v>\d{3}[ -]?\d{3}|\d{4,8})(?-u:\b)",
        ),
        check: any,
        finds: &[
            ("et le code reçu ce matin 493 018 ne marche", "493 018"),
            ("le code sms 481 220 a expiré", "481 220"),
            ("verification code is 118 402", "118 402"),
        ],
        ignores: &["code sms 12", "le code reçu est faux"],
    },
    Rule {
        name: "code of a door with letters",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:digicode|code (?:du |de la |de l'|d')?(?:portail|porte|portillon|entr[ée]e|immeuble|garage|hall|alarme|coffre)|(?:door|gate|entry|alarm|garage|lobby|safe|keypad) code)[^\n\d.]{0,30}?(?-u:\b)(?P<v>(?-i:[A-Z]{0,2}\d{2,6}[A-Z]{0,2}\d{0,4}))(?-u:\b)",
        check: |m| (4..=8).contains(&m.value().len()) && digits(m.value()) >= 3,
        finds: &[
            ("du Lavoir, code portail 48B12, insuline", "48B12"),
            ("digicode changé, nouveau 7419A", "7419A"),
        ],
        ignores: &["code porte 12", "door code is broken"],
    },
    Rule {
        name: "key of a wireless network",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:cl[ée]|key|pass|code|pw) ?[:=] ?(?P<v>[^\s,;]{6,40})",
        check: |m| {
            looks_like_password(m.value())
                && !is_reference(m.value())
                && m.preceded_by(60, &["wifi", "wi-fi", "wlan", "ssid", "réseau", "hotspot"])
        },
        finds: &[(
            "wifi invité: LesMarmottes / clé: neige*fondue*24",
            "neige*fondue*24",
        )],
        ignores: &["wifi key: required", "clé: neige*fondue*24"],
    },
    Rule {
        name: "reservation",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:r[ée]servation|booking|pnr|record locator|dossier voyage|reserva|buchung|confirmation)(?: (?:code|ref|r[ée]f[ée]rence|n°|no|number|sncf|air france|eurostar|is|est))*\.? ?[:#]? ?(?P<v>(?-i:[A-Z0-9]{6}))(?-u:\b)",
        check: |m| capitals(m.value()) > 0 && digits(m.value()) > 0,
        finds: &[("réservation SNCF QKRT7X, voiture 14", "QKRT7X")],
        ignores: &["booking STATUS", "réservation 202412"],
    },
    Rule {
        name: "identifier with the prefix of a service",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)[a-z]{2,6}(?:_[a-z]{2,6})?_[A-Za-z0-9]{8,40}(?-u:\b)",
        check: |m| {
            let last = m.value().rsplit('_').next().unwrap_or_default();
            m.is_whole()
                && digits(last) >= 2
                && capitals(last) >= 1
                && last.bytes().any(|b| b.is_ascii_lowercase())
        },
        finds: &[("failed cus=cus_int_Pq81LmZx name", "cus_int_Pq81LmZx")],
        ignores: &["read_utf8String", "test_parse_Row", "my_function"],
    },
    Rule {
        name: "plate of South Africa",
        entity: "LICENSE_PLATE",
        pattern: r"(?-u:\b)(?:[A-Z]{2} \d{2} [A-Z]{2} (?:GP|NW|MP|EC|FS|NC|WP|ZN|L)|C[A-Z]{1,2} \d{3}-\d{3})(?-u:\b)",
        check: crate::rule::whole,
        finds: &[
            ("OUT ND 77 KL GP conf", "ND 77 KL GP"),
            ("IN CA 418-207 conf", "CA 418-207"),
        ],
        ignores: &["CA 418-2071"],
    },
    Rule {
        name: "plate read by a camera",
        entity: "LICENSE_PLATE",
        pattern: r"(?i)(?-u:\b)(?:plates?|plaque|lpr|anpr|immat|reg)(?:_?(?:no|number))?[=:] ?['\x22]?(?P<v>(?-i:[A-Z0-9]{1,4}(?:[ -][A-Z0-9]{1,4}){0,3}))(?-u:\b)",
        check: |m| {
            (4..=12).contains(&m.value().len()) && digits(m.value()) > 0 && capitals(m.value()) > 0
        },
        finds: &[("lane2 plate=KX19 ZRB speed=41", "KX19 ZRB")],
        ignores: &["plate=unknown", "reg: 4417"],
    },
    Rule {
        name: "British rights and insurance numbers",
        entity: "NATIONAL_ID",
        pattern: concat!(
            r"(?i)(?-u:\b)share code(?: is|:)? (?P<v>(?-i:[A-Z0-9]{3} ?[A-Z0-9]{3} ?[A-Z0-9]{3}))(?-u:\b)",
            r"|(?i:ni) (?i:no|number|num)\.?(?: is|:)? (?P<a>(?-i:[A-Z]{2} ?\d{2} ?\d{2} ?\d{2} ?[A-D]))(?-u:\b)",
        ),
        check: |m| digits(m.value()) > 0,
        finds: &[
            ("Share code W7K 4QX 9ZR, NI", "W7K 4QX 9ZR"),
            ("NI number QZ 41 27 08 C, name", "QZ 41 27 08 C"),
            ("My NI no. is JK 48 12 77 B, UTR", "JK 48 12 77 B"),
        ],
        ignores: &["share code with the team"],
    },
];
