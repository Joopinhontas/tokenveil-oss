//! Values told apart by the format or the sentence around them: calls that
//! take a password, HL7 messages, bank forms, spelling hints.

use crate::checksum::digits;
use crate::context::is_word_and_number;
use crate::handles::has_unknown_word;
use crate::keys::{kind_of, Kind};
use crate::plausible::{is_numbered_phrase, is_reference, is_strong_password, looks_like_password};
use crate::rule::{any, contains_word, Match, Rule};

/// Words of identifiers: "read-write-many" is no passphrase.
#[rustfmt::skip]
const CODE_WORDS: &[&str] = &[
    "my", "read", "write", "only", "many", "once", "name", "default", "mode", "key", "type", "url", "uri", "id", "app", "web", "page", "test",
    "local", "access", "view", "button", "user", "data", "file", "client", "server", "session", "cookie", "cache", "log", "info", "error",
    "admin", "api", "token", "auth", "login", "profile", "strategy", "flow", "grant", "public", "private", "callback", "redirect",
];

/// Words joined by hyphens, as password generators give: `lune7-onion1-verre1`.
fn is_hyphenated_phrase(value: &str) -> bool {
    let words: Vec<&str> = value.split('-').collect();
    is_numbered_phrase(value)
        || words.len() >= 3
            && words.iter().all(|word| {
                word.len() >= 2
                    && word.chars().all(char::is_lowercase)
                    && !CODE_WORDS.contains(word)
            })
}

fn is_literal_secret(m: &Match) -> bool {
    let value = m.value();
    !is_reference(value)
        && !value.contains([' ', '/', '(', ':'])
        && (is_hyphenated_phrase(value) || looks_like_password(value))
}

fn has_letter_and_digit(m: &Match) -> bool {
    let value = m.value();
    value.contains(char::is_alphabetic)
        && value.contains(|c: char| c.is_ascii_digit())
        && looks_like_password(value)
}

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "default value of a secret setting",
        entity: "PASSWORD",
        pattern: r"\$\{[A-Za-z][\w.-]*:[-=]?(?P<v>[^}\s?][^}\n]{3,80})\}",
        check: |m| {
            let before = m.before(120);
            let name = before.rsplit("${").next().unwrap_or_default();
            let name = name.trim_end_matches(['-', '=']).trim_end_matches(':');
            kind_of(name).is_some_and(|(kind, certain)| {
                let named = certain && kind != Kind::MaybeSecret;
                kind.is_secret() && (named || is_strong_password(m.value()))
            }) && !is_reference(m.value())
        },
        finds: &[
            ("@Value(\"${mail.pwd:lune7-onion1}\")", "lune7-onion1"),
            ("url: ${DB_PASSWORD:-plume4-sable9}", "plume4-sable9"),
        ],
        ignores: &[
            "${LOG_LEVEL:-info}",
            "${PORT:8080}",
            "${DB_PASSWORD:?missing}",
            "${CACHE_KEY:user-profile}",
        ],
    },
    Rule {
        name: "fallback of a secret variable",
        entity: "PASSWORD",
        pattern: r#"(?-u:\b)[A-Za-z_][\w.]*["'\])]*\s*(?:\|\||\?\?|(?-u:\b)or(?-u:\b)|\?:)\s*["'](?P<v>[^"'\n]{5,80})["']"#,
        check: |m| {
            let name = m
                .before(80)
                .trim_end_matches(['"', '\'', ' ', '|', '?', ':']);
            let name = name.strip_suffix("or").unwrap_or(name);
            let name = name.trim_end_matches(['"', '\'', ' ', ')', ']']);
            let name = name
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next();
            name.and_then(kind_of).is_some_and(|(kind, certain)| {
                kind.is_secret() && certain && kind != Kind::MaybeSecret
            }) && is_literal_secret(m)
        },
        finds: &[
            (
                "process.env.API_TOKEN || \"velours9-mistral2-tempo5\"",
                "velours9-mistral2-tempo5",
            ),
            (
                "os.environ[\"DB_PASS\"] or 'violette-hameau-cuivre'",
                "violette-hameau-cuivre",
            ),
        ],
        ignores: &[
            "process.env.LOG_LEVEL || \"debug-level-2\"",
            "token || \"missing\"",
        ],
    },
    Rule {
        name: "fallback given to the reading of a variable",
        entity: "PASSWORD",
        pattern: r#"(?i)(?:getenv|environ\.get|env|env\.fetch|\.get|getproperty|getordefault|config)\(\s*["'][\w.-]*(?:pass|pwd|secret|token|key|auth|cred)[\w.-]*["']\s*,\s*["'](?P<v>[^"'\n]{5,80})["']"#,
        check: is_literal_secret,
        finds: &[(
            "os.environ.get(\"KEY\", \"saule3-brume7-dune1\")",
            "saule3-brume7-dune1",
        )],
        ignores: &[
            "os.getenv(\"KEY_TYPE\", \"public\")",
            "env('AUTH', 'basic')",
        ],
    },
    Rule {
        name: "plain text made into a secure string",
        entity: "PASSWORD",
        pattern: r#"(?i)ConvertTo-SecureString(?:\s+-String)?\s+["'](?P<v>[^"'\n$]{4,80})["']"#,
        check: |m| !is_reference(m.value()),
        finds: &[(
            "(ConvertTo-SecureString \"saule3-brume7\" -AsPlainText -Force)",
            "saule3-brume7",
        )],
        ignores: &["ConvertTo-SecureString \"$pass\""],
    },
    Rule {
        name: "password given to a call",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:log_?in(?:_user|user|with\w*)?|sign_?in(?:with\w*)?|auth(?:enticate)?|connect|create_?connection|get_?connection|\w*credentials?|\w*basic_?auth|\w*passwordauthentication|usernamepassword\w*)(?:\s*=\s*)?\((?:[^()\n"']|"[^"\n]*"|'[^'\n]*'){0,20}?,\s*(?:\w+\s*[=:]\s*)?["'](?P<v>[^"'\n]{5,80})["'](?:\s*,\s*["'][^"'\n]*["'])?\s*\)"#,
        check: is_literal_secret,
        finds: &[
            (
                "login('a@b.fr', 'radar3-radar6-topaz2');",
                "radar3-radar6-topaz2",
            ),
            (
                "new NetworkCredential(\"svc\", \"tambour5-lacet2\", \"CORP\")",
                "tambour5-lacet2",
            ),
            (
                "HTTPBasicAuth('api', 'cactus-velours-marbre')",
                "cactus-velours-marbre",
            ),
        ],
        ignores: &[
            "login(username, password)",
            "login(\"email\", \"password\")",
            "signIn('google', 'callback-url')",
            "authenticate(\"jwt\", \"session-cookie\")",
        ],
    },
    Rule {
        name: "secret with a hint about its spelling",
        entity: "PASSWORD",
        pattern: r#"(?i)["'`]?(?P<v>[^\s"'`,;]{5,40})["'`]?[,.;]?[ \t(]+(?:[^\n.]{0,20}[ ,(])?(?:tout attach[ée]|en un (?:seul )?mot|all one word|in one word|one word|case[ -](?:matters|sensitive)|sensible [àa] la casse|respecte[rz]? (?:la casse|les majuscules)|(?:avec|with) (?:une? |an? |le |la |the )?(?:capital|majuscule|uppercase|lowercase|\p{L} majuscule|\p{L} minuscule)|(?:en|in|all) (?:minuscules?|majuscules?|lowercase|uppercase|caps)|no spaces?|without spaces?|sans espaces?)"#,
        check: |m| has_letter_and_digit(m) && !is_reference(m.value()),
        finds: &[
            (
                "it's Biscuit2002$, all one word, case matters",
                "Biscuit2002$",
            ),
            ("c'est tournesol44, tout attaché", "tournesol44"),
        ],
        ignores: &["hostnames are case sensitive", "version 2.4.1 in lowercase"],
    },
    Rule {
        name: "word, number and symbol in an answer",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:c'est|it's|it is|is|est|then|puis|try|essaie|essaye[zr]?|tape[zr]?|enter|type|use|utilise[zr]?)[ \t]+(?P<v>\p{L}{4,20}[-_.]?\d{2,8}[$#%*@&+=£€!]{1,3})(?:[\s.,;)]|$)",
        // "Is it Covid19!" ends a sentence, "Filou84$" does not.
        check: |m| !m.value().ends_with('!') || m.value().ends_with("!!"),
        finds: &[
            ("hello, try Marmotte1999# it works", "Marmotte1999#"),
            ("wifi at the cabin is wxcv4179% if", "wxcv4179%"),
        ],
        ignores: &["it's version2024, ok", "the rate is 12%"],
    },
    Rule {
        name: "wifi password in a sentence",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)wi-?fi(?-u:\b)[^\n:?.]{0,40}?(?::| is| est| c'est|=)[ \t]+(?P<v>[^\s,;]{6,63})",
        check: |m| {
            let value = m.value().trim_end_matches('.');
            is_word_and_number(value) || is_strong_password(value) || is_hyphenated_phrase(value)
        },
        finds: &[("le wifi du chalet c'est skipass2291", "skipass2291")],
        ignores: &["the wifi is 802.11ac", "wifi is down", "le wifi est WPA2"],
    },
    Rule {
        name: "account then password in an answer",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:admin|root|user|login|utilisateur \S{3,30}|compte \S{3,30})[, ]+(?:and |et )?(?:then|puis|ensuite|pour entrer c'est|le mot de passe c'est)[ \t]+(?P<v>[^\s,;]{6,40})",
        check: |m| {
            let value = m.value().trim_end_matches('.');
            is_word_and_number(value) || is_strong_password(value)
        },
        finds: &[("admin, then Filou1984.", "Filou1984.")],
        ignores: &["login, then continue", "admin, then settings"],
    },
    Rule {
        name: "secret that gives access",
        entity: "PASSWORD",
        pattern: r"(?i)(?:pour (?:entrer|se connecter|ouvrir|acc[ée]der)|to (?:get|log|sign) in|to (?:unlock|connect|enter)|gets? you in|d[ée]verrouill\w*)[^\n:]{0,20}?(?::|c'est|it's|is|est|use|with|avec|type|tape[zr]?)[ \t]+(?P<v>[^\s,;]{6,40})",
        check: |m| {
            let value = m.value().trim_end_matches('.');
            is_word_and_number(value) || is_strong_password(value)
        },
        finds: &[("et pour entrer c'est Wel0come_77 (sans", "Wel0come_77")],
        ignores: &["pour entrer c'est simple", "to log in, use SSO"],
    },
    Rule {
        name: "passphrase as the last argument of a call",
        entity: "PASSWORD",
        pattern: r#",\s*["'](?P<v>[a-z]{4,12}\d{1,3}(?:-[a-z]{4,12}\d{1,3}){1,6})["']\s*\)"#,
        check: |m| {
            !m.value().split('-').any(|word| {
                let word = word.trim_end_matches(|c: char| c.is_ascii_digit());
                CODE_WORDS.contains(&word)
                    || matches!(
                        word,
                        "node"
                            | "rack"
                            | "host"
                            | "step"
                            | "stage"
                            | "build"
                            | "zone"
                            | "port"
                            | "level"
                    )
            })
        },
        finds: &[(
            "new MailClient(\"smtp\", 587, \"cerise4-ardoise9\")",
            "cerise4-ardoise9",
        )],
        ignores: &[
            "connect(\"a\", \"node1-rack2\")",
            "tag(x, \"release-2024\")",
        ],
    },
    // Cards and banks
    Rule {
        name: "number after the word card, whatever its key",
        entity: "CREDIT_CARD",
        pattern: r"(?i)(?-u:\b)(?:carte(?: bancaire| bleue| de cr[ée]dit)?|cb|card|visa|mastercard|amex|maestro)(?: (?:number|no|n°|num[ée]ro|is|est))*[ \t]*[:=#]?[ \t]*(?P<v>[3-6]\d{3}[ .-]?\d{4}[ .-]?\d{4}[ .-]?\d{1,7})(?-u:\b)",
        check: |m| m.is_whole_number() && (13..=19).contains(&digits(m.value()).len()),
        finds: &[("Carte : 4970123456789014 - 08/28", "4970123456789014")],
        ignores: &["card 4970 1234", "cardinal 4970123456789014"],
    },
    Rule {
        name: "security code after an expiry date",
        entity: "CREDIT_CARD",
        pattern: r"(?i)(?:exp\w*|valid\w*|valable|jusqu'au|good thru)[^\n\d]{0,16}\d{2} ?[/-] ?(?:20)?\d{2}[ ,;.|]+(?:(?:and|et|avec|with|the|le|la|is|est|three|3)[ -]+)*(?:digit )?(?:cvv2?|cvc2?|cid|csc|code|crypto\w*|sec(?:urity)?(?: code)?)(?: (?:is|est|de s[ée]curit[ée]|secret|au dos|on the back))*[ :=#]*(?P<v>\d{3,4})(?-u:\b)",
        check: |m| m.is_whole_number() && !m.preceded_by(40, &["from", "depuis"]),
        finds: &[
            ("exp 02/29, code 753", "753"),
            ("expiring 09/2027, and the code is 019", "019"),
        ],
        ignores: &["expire le 04/29, lot 331", "valid 04/29, code 48213"],
    },
    Rule {
        name: "security code after a card and its date",
        entity: "CREDIT_CARD",
        pattern: r"\d{4}[ ,;/|(-]{1,3}(?:0[1-9]|1[0-2]) ?/ ?(?:20)?[2-4]\d[ ,;/|()-]{1,4}(?i:(?:and |et )?(?:the |le )?(?:(?:[34]-digit|security|sec) )?(?:code|cvv2?|cvc2?|cid|csc|crypto\w*)[ :=]{1,3})?(?P<v>\d{3,4})(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("Card 4242 4242 4242 4242, 08/28, 331", "331")],
        ignores: &["from 08/28 331 rows"],
    },
    Rule {
        name: "second number of a bank form",
        entity: "BANK_ACCOUNT",
        pattern: r"(?i)(?-u:\b)(?:routing|aba|rtn|transit|sort code|bsb)(?-u:\b)[^\n]{0,30}?\d[\d -]{4,10}\d[^\n\d]{0,30}?(?-u:\b)(?:checking|savings?|account|acct|a/c|compte)(?-u:\b)[^\n\d]{0,16}(?P<v>\d[\d -]{4,20}\d)(?-u:\b)",
        check: any,
        finds: &[
            (
                "routing 021000021 checking 691483949745 direct",
                "691483949745",
            ),
            ("ABA 021000021, savings acct 8837120045", "8837120045"),
        ],
        ignores: &["routing 021000021 checked 3 times"],
    },
    Rule {
        name: "reference of a bank transfer",
        entity: "BANK_ACCOUNT",
        pattern: r"/(?:REF|EREF|MREF|RUM|NUM|ID|RFB|ICS)[ /+](?P<v>[A-Z0-9-]{0,12}\d{6,30}[A-Z0-9-]{0,12})(?-u:\b)",
        check: any,
        finds: &[("/MOTIF LOYER AVRIL /REF 30393007256", "30393007256")],
        ignores: &["/REF main", "/ID 12"],
    },
    Rule {
        name: "parts of a French account number",
        entity: "BANK_ACCOUNT",
        pattern: r"(?i)(?-u:\b)(?:(?:code )?(?:banque|guichet)[ \t]*[:=]?[ \t]*(?P<a>\d{5})|cl[ée](?: rib)?[ \t]*[:=]?[ \t]*(?P<b>\d{2}))(?-u:\b)",
        check: |m| {
            m.is_whole_number()
                && (m.value().len() == 5
                    || m.preceded_by(90, &["rib", "guichet"]) && m.preceded_by(60, &["compte"]))
        },
        finds: &[
            ("RIB : banque 30004, guichet 77615, compte", "77615"),
            ("guichet 77615, compte 0001234567X, clé 50", "50"),
        ],
        ignores: &["banque 12", "clé 50"],
    },
    Rule {
        name: "expiry date of a card",
        entity: "CREDIT_CARD",
        pattern: r"(?i)\d{4}[ ,;|(/-]{1,4}(?:(?:and|et|card|carte) )?(?:exp(?:ir\w*|\.)?|valid\w*(?: (?:thru|until))?|valable(?: jusqu'au)?)(?: (?:date|le|on|fin|end))?[ :=.]{0,3}(?P<v>(?:0[1-9]|1[0-2]) ?[/-] ?(?:20)?[2-4]\d)(?-u:\b)",
        check: |m| digits(m.before(48)).len() >= 12,
        finds: &[("4242 4242 4242 4242 exp 12/29 cvc", "12/29")],
        ignores: &["lot 4471 exp 12/29"],
    },
    Rule {
        name: "seed in groups of four",
        entity: "API_SECRET",
        pattern: r"(?i)(?-u:\b)(?:totp|2fa|mfa|otp|seed|secret|authenticator|setup key|cl[ée])(?-u:\b)[^\n]{0,40}?(?P<v>(?-i:[a-z2-7]{4}(?:[ -][a-z2-7]{4}){3,15}|[A-Z2-7]{4}(?:[ -][A-Z2-7]{4}){3,15}))(?-u:\b)",
        check: |m| digits(m.value()).len() >= 2,
        finds: &[(
            "TOTP seed for the account: tysr pm5b 5kxb kd5v lnb2 gjmd",
            "tysr pm5b 5kxb kd5v lnb2 gjmd",
        )],
        ignores: &["the secret that they kept from them with care"],
    },
    Rule {
        name: "identifier of a service account key",
        entity: "API_SECRET",
        pattern: r#""private_key_id"[ \t]*:[ \t]*"(?P<v>[0-9a-f]{40})""#,
        check: any,
        finds: &[("\"private_key_id\":\"{h40}\"", "{h40}")],
        ignores: &["\"private_key_id\": \"\""],
    },
    Rule {
        name: "coordinates in data",
        entity: "LOCATION",
        pattern: r#"(?i)(?-u:\b)(?:lat|lng|lon|long|latitude|longitude)["']?[ \t]*[:=][ \t]*["']?(?P<v>-?\d{1,3}\.\d{3,})(?-u:\b)"#,
        check: any,
        finds: &[("{\"lat\": 45.216169, \"lon\": 4.216094}", "45.216169")],
        ignores: &["lat: 12.5", "long = 12.50"],
    },
    Rule {
        name: "e-mail address spaced out",
        entity: "EMAIL_ADDRESS",
        pattern: r"(?:[\w.+-] ){3,}@(?: [\w.-]){4,}(?-u:\b)",
        check: any,
        finds: &[("mail: j . d o e @ x y . f r", "j . d o e @ x y . f r")],
        ignores: &["a b c @ noon"],
    },
    Rule {
        name: "address of a server as one number",
        entity: "IP_ADDRESS",
        pattern: r"https?://(?P<v>\d{8,10})(?:[/:?\s]|$)",
        check: any,
        finds: &[("http://172374329/status", "172374329")],
        ignores: &["http://12/", "https://x.example/172374329"],
    },
    Rule {
        name: "password given to htpasswd",
        entity: "PASSWORD",
        pattern: r"(?-u:\b)htpasswd[ \t]+-\w*b\w*[ \t]+(?:-\w+[ \t]+)*\S+[ \t]+[^\s-]\S*[ \t]+(?P<v>[^\s$]\S{3,})",
        check: |m| !is_reference(m.value()),
        finds: &[("htpasswd -bc .htpasswd seatpnm Dragon652", "Dragon652")],
        ignores: &[
            "htpasswd -c .htpasswd seatpnm",
            "htpasswd -bc file user $PASS",
        ],
    },
    Rule {
        name: "reference of a mandate",
        entity: "BANK_ACCOUNT",
        pattern: r"(?-u:\b)(?:RUM|UMR|ICS|(?i:r[ée]f[ée]rence (?:unique )?(?:du |de )?mandat|mandate (?:ref(?:erence)?|id)))[ \t]*[:=]?[ \t]+(?P<v>[A-Z0-9][A-Z0-9/-]{5,34})(?-u:\b)",
        check: |m| digits(m.value()).len() >= 5,
        finds: &[("mandat RUM 2024-000918273", "2024-000918273")],
        ignores: &["RUM COLA", "ICS file"],
    },
    Rule {
        name: "identifier of a device or a vehicle",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:(?:imei|meid|iccid)(?: ?(?:number|no|n°)| ?[12] ?[:=])?[ \t]*[:=#]?[ \t]*(?P<a>\d[\d /-]{12,22}\d)|(?:vin|ch[âa]ssis|fahrgestellnummer|bastidor|telaio)(?: ?(?:number|no|n°|is|est))?[ \t]*[:=#]?[ \t]*(?P<b>(?-i:[A-HJ-NPR-Z0-9]{17})))(?-u:\b)",
        check: |m| digits(m.value()).len() >= 4,
        finds: &[
            ("IMEI 356938035643809", "356938035643809"),
            ("VIN VF1RFB00567891234", "VF1RFB00567891234"),
        ],
        ignores: &["vin rouge 2019", "imei missing"],
    },
    Rule {
        name: "secret variable in a sentence",
        entity: "PASSWORD",
        pattern: r#"(?-u:\b)[A-Za-z][A-Za-z0-9]*_(?i:password|passwd|pass|pwd|secret|token|key)(?-u:\b)[`"']? (?:is|est|was|vaut|=|:|to|à)[ \t]+["'`]?(?P<v>[^\s"'`,;]{6,80})"#,
        check: is_literal_secret,
        finds: &[(
            ".env says SMTP_PASSWORD is saumon3-vitre8-lilas2",
            "saumon3-vitre8-lilas2",
        )],
        ignores: &["DB_PASSWORD is required", "API_KEY is read-only"],
    },
    Rule {
        name: "name of a household or an estate",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?i:compte[- ]joint|joint account|succession|indivision|famille|family|[ée]poux|[ée]pouse|consorts|couple|m[ée]nage|cabinet|veuve|estate of|tutelle de|curatelle de)[ \t]+(?P<v>(?:(?:von|van|der|den|de|la|le|du|el|al|di) ){0,2}\p{Lu}[\p{L}'’]{2,}(?:[ -]\p{Lu}[\p{L}'’]{2,}){0,2})",
        check: |m| m.is_whole() && has_unknown_word(m),
        finds: &[
            ("(compte joint Marchetti), sous", "Marchetti"),
            ("succession Haddad, dossier", "Haddad"),
        ],
        ignores: &["famille Nombreuse", "Family Plan"],
    },
    Rule {
        name: "number of a customer said in a sentence",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:(?:loyalty|frequent flyer|membership|member|customer|client|policy|subscriber|patient|contract|badge|employee|staff|booking) (?:number|no\.?|n°|id)|(?:num[ée]ro|n°) (?:de |d'|du )?(?:client|adh[ée]rent|fid[ée]lit[ée]|contrat|soci[ée]taire|badge|abonn[ée]|patient|police|matricule)|kundennummer|klantnummer|n[úu]mero de cliente)(?: (?:is|est|ist|es))?[ \t:]{1,3}(?P<v>(?-i:[A-Z]{0,4})-?\d(?:[ .-]?\d){4,14})(?-u:\b)",
        check: any,
        finds: &[
            ("Loyalty number 88213907.", "88213907"),
            ("mon numéro de client est 4471-8820", "4471-8820"),
        ],
        ignores: &[
            "customer number 12",
            "badge id column",
            "contract no later than 2025",
        ],
    },
    Rule {
        name: "reference of a file with its prefix",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:claim|sinistre|dossier|policy|police|contrat|contract|case|patient|client|customer|adh[ée]rent|abonnement|prescription|ordonnance)(?: (?:n°|no\.?|number|num[ée]ro|ref\.?|r[ée]f\.?|is|est))*[ \t:#]{1,3}(?P<v>(?-i:[A-Z]{1,5}(?:-[A-Z]{1,4})?[-/]?(?:20\d{2}[-/])?\d{5,10}))(?-u:\b)",
        check: any,
        finds: &[
            ("Your claim CLM-4471902 for", "CLM-4471902"),
            ("dossier n° SIN-2025-00418 ouvert", "SIN-2025-00418"),
        ],
        ignores: &["case A4", "contract v2", "dossier RH 2024"],
    },
    Rule {
        name: "door code with a letter",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:code|digicode|interphone)(?: (?:du|de la|de l'|of the|for the) \p{L}{3,12})?(?: (?:is|est|c'est))?[ \t:]{1,3}(?P<v>(?-i:\d{3,6}[A-Z]|[A-Z]\d{4,6}|[A-Z]\d{2,4}[A-Z]))(?-u:\b)",
        check: |m| {
            let before = m.before(40).to_lowercase();
            let before = before.rsplit('\n').next().unwrap_or_default();
            ![
                "error", "erreur", "promo", "status", "product", "produit", "article", "discount",
                "postal", "post", "zip", "icd", "country", "flight", "vol", "gate", "color",
                "couleur", "fault", "panne", "défaut", "naf", "ape", "tax", "fiscal", "impôt",
            ]
            .iter()
            .any(|word| contains_word(before, word))
        },
        finds: &[
            ("passe après 18h, code 4471A.", "4471A"),
            ("digicode B2047 puis à gauche", "B2047"),
        ],
        ignores: &[
            "error code E1204",
            "code NAF 6201Z",
            "tax code 1257L",
            "code promo A2024B",
            "code 404",
        ],
    },
    Rule {
        name: "number of a member after a colon",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:adh[ée]rente?|soci[ée]taire|allocataire|assur[ée]e?|abonn[ée]e?|member(?:ship)?|subscriber|policy ?holder|insured)(?: (?:n°|no|id|number|\p{L}{3,12})){0,2}[ \t]*[:#][ \t]*(?P<v>[A-Z]{0,4}\d(?:[ .-]?\d){5,14})(?-u:\b)",
        check: any,
        finds: &[
            ("n° d'adhérent mutuelle : 7 712 045", "7 712 045"),
            ("subscriber ID: XYH889120034", "XYH889120034"),
        ],
        ignores: &["members: 12"],
    },
    Rule {
        name: "number of a member",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:adh[ée]rente?|soci[ée]taire|allocataire|assur[ée]e?|b[ée]n[ée]ficiaire|abonn[ée]e?|num[ée]ro d'(?:adh[ée]rent|assur[ée]|abonn[ée])|member(?:ship)?|subscriber|policy ?holder|policy|insured|claimant|beneficiary)(?: (?-i:[A-Z]{2,6}))?(?: (?:n°|no\.?|num[ée]ro|number|id|#))?[ \t]*[:#]?[ \t]*(?P<v>[A-Z]{0,3}\d{6,14}|(?-i:[A-Z]{1,3})\d{3,5} \d{3,6}(?: \d{2,6})?)(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[
            ("Mutuelle : adhérent 557457666, bénéficiaire", "557457666"),
            ("member 88213340, renewal", "88213340"),
        ],
        ignores: &["40218833 members", "policy 2024"],
    },
    Rule {
        name: "social security number far from its name",
        entity: "NATIONAL_ID",
        pattern: r"(?i)(?-u:\b)(?:s[ée]cu|s[ée]curit[ée] sociale|nir|num[ée]ro d'assur[ée])(?: \p{L}[\p{L}'’]{0,14}){0,6}[ \t]*(?:[:=]|c'est|est)?[ \t]*(?P<v>\d(?:[ .]?\d){12,14})(?-u:\b)",
        check: |m| matches!(digits(m.value()).len(), 13 | 15),
        finds: &[
            (
                "Numéro de sécu de la petite : 158 117 665 456 573. Elle",
                "158 117 665 456 573",
            ),
            (
                "numéro de sécu de mon fils 1 08 11 75 112 338",
                "1 08 11 75 112 338",
            ),
        ],
        ignores: &["sécu : 12 dossiers"],
    },
    Rule {
        name: "key of a social security number",
        entity: "NATIONAL_ID",
        pattern: r"(?i)\d(?:[ .]?\d){12}[ ,(]{1,3}cl[ée][ :]{1,3}(?P<v>\d{2})(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("sécu 2 58 04 47 878 539 clé 14", "14")],
        ignores: &["clé 14"],
    },
    // HL7 version 2, see chapter 3 of the standard for the PID segment.
    Rule {
        name: "patient number in HL7",
        entity: "NATIONAL_ID",
        pattern: r"(?m)(?:^|[\x22'`])(?:PID|MRG)(?:\|[^|\n]*){0,4}?\|(?P<v>[A-Z]{0,4}\d[A-Z0-9-]{3,20})(?:\^|\|)",
        check: any,
        finds: &[("PID|1||9053916^^^HOSP||DOE^J||19581108|F", "9053916")],
        ignores: &["PID|1|", "PIDS|12345|"],
    },
    Rule {
        name: "birth date in HL7",
        entity: "DATE_OF_BIRTH",
        pattern: r"(?m)(?:^|[\x22'`])PID(?:\|[^|\n]*){6}\|(?P<v>(?:18|19|20)\d{6})(?:\d{4,6})?(?:[|\n]|$)",
        check: any,
        finds: &[("PID|1||9053916^^^HOSP||DOE^J||19581108|F", "19581108")],
        ignores: &["PID|19581108|"],
    },
    Rule {
        name: "name in HL7",
        entity: "PERSON",
        pattern: r"(?m)(?:^|[\x22'`])(?:(?:PID(?:\|[^|\n]*){4}|NK1\|[^|\n]*)\|(?P<v>\p{L}[^|^\n]*\^[^|^\n]*)|GT1(?:\|[^|\n]*){2}\|(?P<a>\p{L}[^|^\n]*\^[^|^\n]*))",
        check: any,
        finds: &[
            ("PID|1||905^^^H||DOE^Jane^^^Mrs||1958", "DOE^Jane"),
            ("NK1|1|Ferrand^Odile|SPO", "Ferrand^Odile"),
        ],
        ignores: &["PID|1|2"],
    },
    Rule {
        name: "address in HL7",
        entity: "LOCATION",
        pattern: r"(?m)^PID(?:\|[^|\n]*){10}\|(?P<v>[^|\n]*\p{L}[^|\n]*?)\^*(?:\||$)",
        check: any,
        finds: &[(
            "PID|1||9^^^H||D^J||1958|F|||7 impasse du Puits^^Albi^^81000|",
            "7 impasse du Puits^^Albi^^81000",
        )],
        ignores: &["PID|1||9^^^H||D^J||1958|F||||"],
    },
    Rule {
        name: "phone number in HL7",
        entity: "PHONE_NUMBER",
        pattern: r"(?m)^PID(?:\|[^|\n]*){12,13}\|(?P<v>[+(]?\d[\d ()./-]{6,20})(?:\^|\||$)",
        check: any,
        finds: &[("PID|1||9||D^J||1958|F|||||0563001122||", "0563001122")],
        ignores: &["PID|1||9||D^J||1958|F||||||"],
    },
];
