//! Secrets, places and accounts that no word announces: only their form, or
//! the command that printed them, tells what they are.

use crate::lexicon::{is_family, is_given};
use crate::plausible::{is_reference, is_strong_password, looks_like_password};
use crate::rule::{any, Match, Rule};
use crate::words::is_in_dictionary;

/// Words of a sticker, a note or a ticket about access to something.
#[rustfmt::skip]
const ACCESS: &[&str] = &[
    "wifi", "wi-fi", "wlan", "ssid", "router", "routeur", "box", "nas", "login", "logins", "log", "access", "accès", "acces", "admin", "compte", "account", "connexion", "connecter", "connect",
    "network", "réseau", "reseau", "portal", "portail", "vpn", "identifiants", "credentials", "printer", "imprimante", "session", "console", "intranet", "extranet", "server", "serveur", "zugang",
    "acceso", "red", "netzwerk", "mailbox", "webmail", "guest", "staff", "hotspot", "modem",
];

fn near_access(m: &Match) -> bool {
    m.preceded_by(120, ACCESS)
}

/// The right side of `account / secret`.
fn is_second_half(m: &Match) -> bool {
    let value = m.value();
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let symbol = value.contains(|c: char| !c.is_alphanumeric());
    let dotted_words = value.split('.').count() >= 3
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(char::is_alphanumeric))
        && value.contains(char::is_alphabetic);
    looks_like_password(value)
        && !is_reference(value)
        && (is_strong_password(value) && symbol || near_access(m) && digits >= 2)
        || near_access(m) && dotted_words && digits > 0 && value.len() >= 10
}

/// Three words or more, none of which judges the phrase instead of being it.
fn is_phrase(m: &Match) -> bool {
    const ABOUT: &[&str] = &[
        "trop",
        "très",
        "pas",
        "plus",
        "too",
        "very",
        "not",
        "longue",
        "courte",
        "short",
        "long",
        "expired",
        "expirée",
        "wrong",
        "fausse",
        "required",
        "demandée",
        "incorrecte",
        "invalide",
        "the",
        "same",
    ];
    let value = m.value().to_lowercase();
    (3..=12).contains(&value.split_whitespace().count())
        && !value.split_whitespace().any(|word| ABOUT.contains(&word))
}

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "secret after the account and a slash",
        entity: "PASSWORD",
        pattern: r#"(?m)[\p{L}\p{N}][\p{L}\p{N}._@-]{2,40} / (?P<v>[^\s"'«»/]{8,60}?)(?:["'»]|[.,;)]?(?:\s|$))"#,
        check: is_second_half,
        finds: &[
            ("le NAS, post it \"admin / Glycine-58*\" et", "Glycine-58*"),
            (
                "Wifi (staff): OAK-Staff / teapot.badger.63\n",
                "teapot.badger.63",
            ),
            ("router: Fibre-201 / mooncactus41\n", "mooncactus41"),
        ],
        ignores: &[
            "Python 3.12 / node-22.11.0 only",
            "lundi / mercredi",
            "Widget-201 / gadget-family",
        ],
    },
    Rule {
        name: "phrase that opens a vault",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:la phrase|the phrase|phrase|die phrase|la frase)(?: secr[eè]te| magique| de passe| secr[eè]te)?(?: (?:du|de la|of the|for the|for|pour le) [\p{L}\p{N}-]{2,20})? ?(?:c'est|it's|est|is|was|ist|es|:)\s*:?\s*["«“]?\s*(?P<v>\p{L}[\p{L}'’ -]{8,80}?)\s*(?:["»”.,;)\n]|$)"#,
        check: |m| {
            is_phrase(m)
                && m.preceded_by(
                    160,
                    &[
                        "coffre",
                        "keepass",
                        "wallet",
                        "passe",
                        "password",
                        "passphrase",
                        "vault",
                        "bitwarden",
                        "1password",
                        "unlock",
                        "déverrouiller",
                        "disque",
                        "disk",
                        "seed",
                        "clé",
                        "key",
                        "safe",
                        "tresor",
                    ],
                )
        },
        finds: &[(
            "pour le coffre Keepass la phrase est deux merles mangent du raisin ».",
            "deux merles mangent du raisin",
        )],
        ignores: &[
            "la phrase est trop longue pour le coffre.",
            "the password policy: the phrase is not very good.",
        ],
    },
    Rule {
        name: "quoted words used as a key",
        entity: "PASSWORD",
        pattern: r#"(?i)["«“]\s*(?P<v>\p{L}[\p{L}\p{N}'’ -]{5,80}?)\s*["»”] (?:comme|as|en guise de|als|como)(?: (?:the|a|la|le|une|un))? (?:cl[eé]|mot de passe|mdp|code|key|password|passphrase|passwort|clave|contrase[ñn]a)"#,
        check: any,
        finds: &[(
            "réseau X, \"brume sur le lac\" comme clé.",
            "brume sur le lac",
        )],
        ignores: &["traduire \"bonjour\" comme dans un livre"],
    },
    Rule {
        name: "combination of a safe",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:\d{1,2} ?(?:à |to the |nach )?(?:left|right|gauche|droite|links|rechts|izquierda|derecha)|(?:left|right|gauche|droite|links|rechts) ?(?:à |to )?\d{1,2})(?:(?:(?:,| -| puis| then| et| and|;)+ ?| )(?:\d{1,2} ?(?:à |to the |nach )?(?:left|right|gauche|droite|links|rechts|izquierda|derecha)|(?:left|right|gauche|droite|links|rechts) ?(?:à |to )?\d{1,2})){1,5}(?-u:\b)",
        check: any,
        finds: &[
            (
                "Safe: 31 left, 7 right, 44 left.",
                "31 left, 7 right, 44 left",
            ),
            (
                "coffre 12 à droite, 40 à gauche puis 9 à droite",
                "12 à droite, 40 à gauche puis 9 à droite",
            ),
        ],
        ignores: &["2 left in stock", "keep 10 left, the rest is gone"],
    },
    Rule {
        name: "secret printed by a command",
        entity: "PASSWORD",
        pattern: r"(?m)^(?:[^\n]{0,40}?[$#>%] ?[^\n]*?)?(?:get secrets?(?-u:\b)[^\n]*(?:base64 (?:-d|-D|--decode)|go-template)|vault (?:kv )?(?:get|read)[^\n]*-field|get-secret-value[^\n]*(?:SecretString|text)|(?:^|\W)pass (?:show )?[\w/.-]+$|op read |secrets versions access |gopass show -o|security find-generic-password[^\n]*-w)[^\n]*\r?\n(?P<v>[^\s$#>{][^\s]{3,200})[ \t]*$",
        check: |m| !m.value().eq_ignore_ascii_case("error") && !m.value().ends_with(':'),
        finds: &[
            (
                "$ kubectl get secret db -o jsonpath='{.data.p}' | base64 -d\nfern|larch|17\n$ ",
                "fern|larch|17",
            ),
            (
                "$ vault kv get -field=value secret/mail\nsaffron~04\n",
                "saffron~04",
            ),
        ],
        ignores: &["$ kubectl get pods\nNAME\n", "$ vault status\nSealed\n"],
    },
    Rule {
        name: "payment address",
        entity: "BANK_ACCOUNT",
        pattern: r"(?-u:\b)[A-Za-z0-9][A-Za-z0-9._-]{2,40}@(?:ok[a-z]{3,16}|upi|ybl|ibl|axl|apl|paytm|[a-z]{2,16}(?:bank|pay|upi))(?-u:\b)",
        check: |m| !m.after(2).starts_with(['.', '-', ':', '/', '@']),
        finds: &[("upi: priyak88@okmerbank", "priyak88@okmerbank")],
        ignores: &["deploy@merbank.example", "git@bank:repo"],
    },
    Rule {
        name: "door and number of a house",
        entity: "LOCATION",
        pattern: r"(?i)(?-u:\b)(?:flat|apt\.?|apartment|unit|appt\.?|appartement|wohnung|piso|suite) ?[0-9]{0,3}[a-z]?,? \d{1,5}[a-z]?(?-u:\b)(?: \p{Lu}[\p{L}.]*){0,4}",
        check: |m| {
            m.value().bytes().filter(u8::is_ascii_digit).count() >= 2
                && m.value().contains(',')
                && !m.after(8).trim_start().starts_with(['€', '$', '%'])
        },
        finds: &[
            ("Customer: flat 2, 96\n", "flat 2, 96"),
            ("to apt 7B, 2210 N Kedzie, Chicago", "apt 7B, 2210 N Kedzie"),
        ],
        ignores: &["unit 4 of 12", "flat 20% off"],
    },
    Rule {
        name: "plot in an estate",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:(?i:plot|lot|shop|door|house|h\.?|d\.?|flat)(?: ?(?:[Nn]o\.?|#))? ?|SC[FO] )\d[\w/-]{0,10},? (?:(?:Phase|Sector|Block|Road|Street|Cross|Main|Stage|Lane)(?: No\.?)? ?\w{1,4}|(?:\p{Lu}[\p{L}']+ ){1,3}(?:Road|Rd|Street|St|Lane|Ln|Drive|Dr|Avenue|Ave|Way|Close|Court|Ct|Highway|Hwy|Track|Nagar|Marg|Colony))(?-u:\b)",
        check: any,
        finds: &[
            ("addr: Lot 12 Quarry Rd, via Mudgee", "Lot 12 Quarry Rd"),
            ("SCF 22, Phase 5 market", "SCF 22, Phase 5"),
            (
                "H.No. 4-11-87, Road No. 3, Hills",
                "H.No. 4-11-87, Road No. 3",
            ),
        ],
        ignores: &["lot 12 of 40", "shop 3 times"],
    },
    Rule {
        name: "street written with its abbreviation",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:C/|Cl\.|Cll\.|Avda\.?|Avd\.|Pza\.|Plza\.|Pl\.|Ctra\.|P\.º|Trav\.|R\.|Av\.|Str\.|Bd\.?|Bld\.?|Imp\.|Chem\.|All\.|V\.le|P\.zza|P\.za|ul\.) ?(?:(?:de|del|da|do|dos|las?|los|des?|du|of) ){0,3}\p{Lu}[\p{L}'’.-]+(?: (?:(?:de|del|da|do|la|du|y|e) )?\p{Lu}[\p{L}'’-]+){0,3},? ?(?:n[.º°]+ ?)?\d{1,4}(?:[-/]\d{1,3})?(?:,? \d{1,2}[.ºª°]+ ?(?:[A-Z](?-u:\b))?)?",
        check: any,
        finds: &[
            ("llegado a C/ Olmeda 23, 4º A.", "C/ Olmeda 23, 4º A"),
            (
                "Avda. de la Constitución 8, Soria",
                "Avda. de la Constitución 8",
            ),
            ("ul. Lipowa 17", "ul. Lipowa 17"),
        ],
        ignores: &["C/C++ 17", "vs. Paris 3"],
    },
    Rule {
        name: "house with a name",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:(?:The )?(?:\p{Lu}[\p{L}']+ ){0,2}(?:Cottage|Farm|Farmhouse|House|Lodge|Barn|Manor|Villa|Forge|Rectory|Vicarage|Grange|Hall|Old \p{Lu}\p{L}+), )(?:\p{Lu}[\p{L}']+ ){1,3}(?:Road|Rd|Street|St|Lane|Ln|Drive|Avenue|Ave|Way|Close|Hill|Row|Green|Terrace|Crescent)(?-u:\b)",
        check: any,
        finds: &[
            (
                "should be Holly Cottage, Back Lane, Settle",
                "Holly Cottage, Back Lane",
            ),
            (
                "to The Old Dairy, Pound Street, now",
                "The Old Dairy, Pound Street",
            ),
        ],
        ignores: &["the White House, then Wall Street"],
    },
    Rule {
        name: "Dutch postal code after a street",
        entity: "LOCATION",
        pattern: r"(?-u:\b)[1-9]\d{3} ?[A-Z]{2}(?-u:\b)",
        check: |m| {
            let before = m.before(60).to_lowercase();
            m.is_whole()
                && [
                    "straat", "gracht", "weg ", "laan", "plein", "kade", "dijk", "singel", "adres",
                    "postcode", "steeg",
                ]
                .iter()
                .any(|word| before.contains(word))
        },
        finds: &[("Keizersgracht 88 / 1015 CT / t.a.v.", "1015 CT")],
        ignores: &["port 8080 OK", "1500 MB"],
    },
    Rule {
        name: "key of a wireless network in a sentence",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:wi-?fi|wlan)(?: (?:password|key|code|mot de passe|mdp|clé))? (?:is|est|ist|es|c'est)(?: now| désormais)? (?P<v>[^\s,;]{8,40})",
        check: |m| {
            let digits = m.value().bytes().filter(u8::is_ascii_digit).count();
            digits >= 2
                && looks_like_password(m.value())
                && !is_reference(m.value())
                && !m.value().starts_with("802.11")
        },
        finds: &[("the wifi is badgerhill47, and", "badgerhill47")],
        ignores: &[
            "wifi is 802.11ax-ready",
            "wifi is unstable2 today",
            "wifi is down",
        ],
    },
    Rule {
        name: "password said to be a word",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:password|passcode|passphrase|mot de passe|mdp|passwort|contraseña)(?-u:\b)[^\n.]{0,40}? (?:the word|le mot|das wort|la palabra) ["'«“]?\s?(?P<v>[\p{L}\p{N}]{4,30})"#,
        check: |m| {
            !matches!(
                m.value().to_lowercase().as_str(),
                "password" | "passe" | "that" | "itself"
            )
        },
        finds: &[(
            "kiosk password is simply the word gooseberry,",
            "gooseberry",
        )],
        ignores: &["the password must not contain the word password"],
    },
    Rule {
        name: "code of a booking",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?i:pnr|booking(?: ref(?:erence)?| code)?|record locator|r[ée]servation|dossier de voyage)(?: (?:is|est|no|n°))?[ :#]+(?P<v>[A-Z0-9]{6})(?-u:\b)",
        check: |m| {
            let letters = m.value().bytes().filter(u8::is_ascii_uppercase).count();
            (1..6).contains(&letters)
        },
        finds: &[("PNR Z4MT8Q, seat", "Z4MT8Q")],
        ignores: &["booking SYSTEM", "PNR format"],
    },
    Rule {
        name: "code of a lock or an alarm",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:alarme?|alarm code|bo[iî]te [àa] cl[ée]s|key ?box|key ?safe|lock ?box|key ?pad|clavier|pavé num[ée]rique|digicode|interphone|portail|portillon|gate|garage|cadenas|padlock|coffre|safe|door code|alarmanlage|alarma|allarme|alarme da casa|schlüsseltresor)(?:\s*[:=]\s*|,? (?:(?:code )?(?:changed|reset|set|switched) to|(?:changé|passé) (?:en|à)|is now|code|is|est|c'est|code is|le code est|PIN) |\s)(?:code\s*[:=]?\s*)?(?P<v>\d{4,8}[A-Z*#]?)(?-u:\b)",
        check: |m| {
            let value = m.value();
            let year = value.len() == 4 && (value.starts_with("19") || value.starts_with("20"));
            let after = m.text[m.range.end..].trim_start().to_lowercase();
            m.is_whole()
                && !year
                && ![
                    "€", "eur", "$", "euros", "m", "kg", "cm", "w", "v", "times", "fois", "db",
                ]
                .iter()
                .any(|unit| {
                    after.strip_prefix(unit).is_some_and(|rest| {
                        !unit.is_ascii() || !rest.starts_with(char::is_alphabetic)
                    })
                })
        },
        finds: &[
            ("Alarm: 4471 then hash", "4471"),
            ("Boîte à clés 3862.", "3862"),
            ("le digicode est 58B, portail 60417A", "60417A"),
        ],
        ignores: &["garage 2024", "alarm 3 times", "portail 1200 €", "gate 12"],
    },
    Rule {
        name: "initial and surname",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?:\p{Lu}\.[ -]?){1,2}(?:\p{Lu}[\p{Ll}'’]+(?:-\p{Lu}\p{Ll}+)?|\p{Lu}{3,})",
        check: |m| {
            let name = m.value().rsplit(['.', ' ']).next().unwrap_or_default();
            let lower = name.to_lowercase();
            let before = m.before(3);
            m.is_whole()
                && !before.ends_with(['.', '-', '/', '\''])
                && !m.value().starts_with("M. ")
                && (is_family(name) || is_given(name) || !is_in_dictionary(&lower))
                && !matches!(lower.as_str(), "coli" | "aureus" | "elegans" | "sapiens")
        },
        finds: &[
            ("le tampon dit \"T. MARCHAL\" et", "T. MARCHAL"),
            ("signé J.-P. Rouvière", "J.-P. Rouvière"),
        ],
        ignores: &["vitamin C. Then", "see fig. B. The"],
    },
];
