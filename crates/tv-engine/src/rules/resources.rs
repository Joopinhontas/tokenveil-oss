//! What the tools of a terminal print about machines, accounts and projects.

use crate::compound::worst;
use crate::rule::{any, contains_word, Rule};
use crate::technical::{explain, Piece};

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "recovery key of a disk",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)\d{6}(?:-\d{6}){7}(?-u:\b)",
        check: any,
        finds: &[(
            "key: 843689-074117-251554-937939-474542-159196-966049-439508",
            "843689-074117-251554-937939-474542-159196-966049-439508",
        )],
        ignores: &["843689-074117-251554"],
    },
    Rule {
        name: "key of a payment service",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)[a-z]{2,6}_(?:live|test|prod|sandbox)_[A-Za-z0-9]{12,64}(?-u:\b)",
        check: |m| {
            let key = m.value().rsplit('_').next().unwrap_or_default();
            key.contains(|c: char| c.is_ascii_digit())
                || key.contains(|c: char| c.is_ascii_uppercase())
                    && key.contains(|c: char| c.is_ascii_lowercase())
        },
        finds: &[("KeyId: zzp_live_{w14}", "zzp_live_{w14}")],
        ignores: &["run_test_configuration", "test_live_reload"],
    },
    Rule {
        name: "number with stars",
        entity: "CREDIT_CARD",
        pattern: r"(?-u:\b)(?:\d{4}|[A-Z]{2}\d{2})(?:[ -]?[\d*xX•]{4}){2,6}(?:[ -]?[\d*xX•]{1,4})?",
        check: |m| hidden(m.value()),
        finds: &[
            ("CB 4970 10** **** 702* AUTO", "4970 10** **** 702*"),
            (
                "sur FR76 **** **** **** **** **** 118",
                "FR76 **** **** **** **** **** 118",
            ),
        ],
        ignores: &["2024 **** ****", "1234 5678 9012"],
    },
    Rule {
        name: "end of a hidden social security number",
        entity: "NATIONAL_ID",
        pattern: r"(?-u:\b)(?:[Xx]{3}|\*{3})[- ](?:[Xx]{2}|\*{2})[- ]\d{4}(?-u:\b)",
        check: any,
        finds: &[("SSN XXX-XX-6630", "XXX-XX-6630")],
        ignores: &["XXX-XX-XXXX"],
    },
    Rule {
        name: "account number in a resource name",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)arn:aws[\w-]*:[\w-]*:[\w-]*:(?P<v>\d{12})(?-u:\b)",
        check: |m| !matches!(m.value(), "123456789012" | "111122223333" | "000000000000"),
        finds: &[("arn:aws:iam::640168430017:user/x", "640168430017")],
        ignores: &["arn:aws:iam::123456789012:user/x", "arn:aws:s3:::bucket"],
    },
    Rule {
        name: "fingerprint of a key",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)SHA256:(?P<v>[A-Za-z0-9+/]{43})(?:=|[^A-Za-z0-9+/]|$)",
        check: any,
        finds: &[("SHA256:{w43}", "{w43}")],
        ignores: &["SHA256:abc"],
    },
    Rule {
        name: "expiry date of a card in data",
        entity: "CREDIT_CARD",
        pattern: r#"(?i)"(?:exp(?:iry|iration)?(?:_?date)?|valid_?thru)"\s*:\s*"(?P<v>(?:0[1-9]|1[0-2])/(?:20)?\d{2})""#,
        check: |m| m.preceded_by(160, &["pan", "card", "number", "cardnumber"]),
        finds: &[(r#""pan":"4532011992600938","exp":"08/28","#, "08/28")],
        ignores: &[r#""lot":"4471","exp":"08/28""#],
    },
    Rule {
        name: "code name of a project",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?:[Pp]rojets?|[Pp]rojects?|[Pp]rojekt|[Pp]royecto|[Pp]rogetto|[Oo]p[ée]ration|[Nn]om de code|[Cc]ode ?name|[Nn]om interne)(?: est| is)?[ :«\x22]{1,3}(?P<v>\p{Lu}{4,16})(?-u:\b)",
        check: |m| {
            explain(&m.value().to_lowercase()) >= Piece::Word && !m.after(1).starts_with(['_', '-'])
        },
        finds: &[
            ("Lentz - projet HÉRISSON - 12h", "HÉRISSON"),
            ("Reise Projekt KORMORAN", "KORMORAN"),
        ],
        ignores: &["the project API", "PROJET HÉRISSON", "projet README"],
    },
    Rule {
        name: "machine that writes a line of a log",
        entity: "HOSTNAME",
        pattern: r"(?m)\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:Z|[+-]\d{2}:?\d{2})?[ ]+(?P<v>[A-Za-z][A-Za-z0-9-]{2,40}(?:\.[A-Za-z0-9.-]+)?)[ ]+[\w./@()-]{2,}(?:\[\d+\])?: ",
        check: |m| worst(m.value()) >= Piece::Word && !is_level(m.value()),
        finds: &[
            (
                "déc. 17 06:02:11 mail-verdier postfix/smtpd[3381]: x",
                "mail-verdier",
            ),
            ("2026-12-01T08:00:13+01:00 orchid sshd[12]: x", "orchid"),
        ],
        ignores: &[
            "06:02:11 localhost kernel: x",
            "06:02:11 INFO main: started",
            "06:02:11 error: started",
        ],
    },
    Rule {
        name: "machine at an address",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?P<v>[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9-]+){2,6})(?:\[| \[| \()\d{1,3}(?:\.\d{1,3}){3}[\])]",
        check: |m| {
            m.value().contains(|c: char| c.is_ascii_digit())
                && m.value().contains(|c: char| c.is_ascii_lowercase())
        },
        finds: &[(
            "connect from lfbn-ren-1-442-18.w90-11.abo.example[90.11.203.18]",
            "lfbn-ren-1-442-18.w90-11.abo.example",
        )],
        ignores: &["from 10.0.0.1 [10.0.0.1]"],
    },
    Rule {
        name: "initial and name of an account",
        entity: "SYSTEM_USER",
        pattern: r"(?:^|[^\w./@$%#:>&-])(?P<v>[a-z]\.[a-z]{4,20}|[a-z]{4,20}\.[a-z])(?:[^\w./(=\[{@:-]|[:.]?\s|$)",
        check: |m| {
            let name = m
                .value()
                .split('.')
                .max_by_key(|part| part.len())
                .unwrap_or_default();
            let file = m.value().len() > 2
                && m.value().ends_with([
                    'a', 'c', 'd', 'g', 'h', 'l', 'm', 'o', 'p', 'r', 's', 'v', 'y',
                ])
                && m.value().rfind('.') == Some(m.value().len() - 2);
            !file && !m.after(3).trim_start().starts_with('=') && explain(name) >= Piece::Unknown
        },
        finds: &[
            ("# p.lagadec 12/2019", "p.lagadec"),
            ("addy.b: its him", "addy.b"),
        ],
        ignores: &[
            "e.target is",
            "p.lagadec()",
            "i.length",
            "main.c",
            "a.pzhqyps = 2",
            "pzhqyps.c",
        ],
    },
    Rule {
        name: "base at the prompt",
        entity: "HOSTNAME",
        pattern: r"(?m)^(?P<v>[a-z][a-z0-9_-]{3,40})[=-][#>] ",
        check: |m| worst(m.value()) >= Piece::Word || m.value().contains('_'),
        finds: &[("claims_prod=> SELECT 1", "claims_prod")],
        ignores: &["postgres=# SELECT 1", "name=value"],
    },
    Rule {
        name: "author in lowercase",
        entity: "PERSON",
        pattern: r"(?m)^[ \t]*(?:\d+[ \t]+)?(?:Author: |Co-authored-by: )?(?P<v>\p{Ll}{2,20}(?: \p{Ll}{2,20}){1,2}) <[^<>\s@]+@[^<>\s]+>",
        check: |m| !contains_word(m.value(), "bot") && !contains_word(m.value(), "reply"),
        finds: &[("    61  zhang wei <{w2}@corp.example>", "zhang wei")],
        ignores: &["12 renovate bot <{w2}@corp.example>"],
    },
    Rule {
        name: "code that opens",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)code(?: (?:est|is|:))?[ :]{1,2}(?P<v>\d{4,8}[A-Z]?)(?-u:\b)",
        check: |m| {
            #[rustfmt::skip]
            const DOORS: &[&str] = &[
                "clé", "clés", "clef", "clefs", "porte", "portail", "digicode", "interphone", "alarme", "immeuble", "badge", "coffre", "cadenas", "boîte", "entrée", "key", "keys", "lockbox", "door", "gate", "alarm", "garage", "building", "padlock", "sms", "reçu", "téléphone", "service", "carte", "card", "schlüssel", "tür", "llave", "puerta",
            ];
            #[rustfmt::skip]
            const OTHERS: &[&str] = &["error", "erreur", "exit", "status", "http", "postal", "zip", "naf", "ape", "return", "retour", "insee", "errno", "sql", "produit", "product", "article"];
            m.preceded_by(80, DOORS) && !m.preceded_by(24, OTHERS)
        },
        finds: &[("la boîte à clés est au 23 rue du Puits, code 4096", "4096")],
        ignores: &["the service returned error code 1064", "exit code 4096"],
    },
    Rule {
        name: "code of something, told in a sentence",
        entity: "PASSWORD",
        pattern: r"(?-u:\b)(?:PIN|pin|[Cc]ode|[Pp]asscode|[Cc]ombination|[Cc]ombinaison)(?: code)? (?:for|of|to|on|de|du|des|pour|sur)(?: \p{L}+){1,4} (?:was|is|est|était|ist|es|:) ?(?P<v>\d{4,8})(?-u:\b)",
        check: any,
        finds: &[("Her PIN for the safe was 5518.", "5518")],
        ignores: &["the code of the error is here"],
    },
    Rule {
        name: "password of words joined by dashes",
        entity: "PASSWORD",
        pattern: r"(?i)(?:^|[^\p{L}\p{N}])(?:passwords?|passwd|passcode|passphrase|pwd|psk|mot de passe|mdp|passwort|kennwort|contraseña|clave|senha|parola|wachtwoord)(?: \p{L}{3,12})?[\x22']?(?:[ \t]*[:=][ \t]*|[ ](?:is|est|ist|es|é|è|now|lautet|was|était)(?: \p{L}{2,6})?[ :]{1,2}|[ ])[\x22'`«]?(?P<v>[\p{L}\p{N}]+(?:[-_][\p{L}\p{N}]+){2,7})(?-u:\b)",
        check: |m| {
            #[rustfmt::skip]
            const NOTIONS: &[&str] = &["end", "only", "based", "encoded", "hashed", "protected", "encrypted", "sensitive", "free", "generated", "time", "factor", "day", "days", "known", "used", "file", "reset", "policy", "hash", "secret", "password", "your", "change", "example", "env", "var", "key", "name", "ci", "ce", "vous", "moi", "dire", "t", "il", "elle", "up", "date", "to"];
            let value = m.value();
            !m.after(1).starts_with(['(', '=', '/', ']', '}', '>'])
                && !value.split(['-', '_']).any(|part| NOTIONS.contains(&part.to_lowercase().as_str()))
                && value != value.to_uppercase()
                // `password: db_user_password_v2`, the name of a variable.
                && (!value.contains('_') || value.contains(|c: char| c.is_ascii_digit()))
        },
        finds: &[
            ("the password is moth-at-midnight, ok", "moth-at-midnight"),
            (
                "mot de passe provisoire Xk7-pomme-Lac, code",
                "Xk7-pomme-Lac",
            ),
            ("psk=tarte-au-citron", "tarte-au-citron"),
        ],
        ignores: &[
            "a password is end-to-end encrypted",
            "password: change-me-now",
            "the password is case-sensitive",
            "password = DB_PASSWORD_PROD",
        ],
    },
    Rule {
        name: "handle that ends with a sign",
        entity: "SYSTEM_USER",
        pattern: r"(?:^|[\s(,:])(?P<v>@[a-z][a-z0-9_.]{2,28}_)(?:[\s,.;:!?)]|$)",
        check: any,
        finds: &[(
            "Customer handle @queen_teniola__, order",
            "@queen_teniola__",
        )],
        ignores: &["@media screen", "a@b_c_"],
    },
    Rule {
        name: "establishment and its name",
        entity: "ORGANIZATION",
        pattern: r"(?:^|[^\p{L}])(?:[ÉEée]cole|[Cc]linique|[Cc]oll[èe]ge|[Ll]yc[ée]e|EHPAD|[Ee]hpad|[Cc]r[èe]che|[Rr][ée]sidence|[Pp]harmacie|[Gg]arage|[Rr]estaurant|[Hh][ôo]tel|[Cc]abinet|[Ff]oyer|[Mm]aternelle|[Aa]uberge|[Bb]rasserie|[Bb]oulangerie|[Aa]ssociation|[Cc]opropri[ée]t[ée]|[Cc]opropri[ée]taires|SCI)(?: (?:du|de la|des|de|de l'))? (?:d'|l')?(?P<v>\p{Lu}[\p{Ll}'’]+(?:-\p{Lu}[\p{Ll}]+)*(?: (?:(?:de|du|des|la|le|les|d'|aux?) ){0,2}\p{Lu}[\p{L}'’-]+){0,3})",
        check: |m| {
            #[rustfmt::skip]
            const KINDS: &[&str] = &["primaire", "maternelle", "élémentaire", "privé", "privée", "public", "publique", "supérieure", "supérieur", "nationale", "normale", "polytechnique", "vétérinaire", "dentaire", "médical", "principal", "principale", "secondaire", "universitaire", "les", "le", "la", "jean", "professionnel", "général"];
            m.is_whole() && !KINDS.contains(&m.value().to_lowercase().as_str())
        },
        finds: &[
            (
                "Directrice : Solange, école Les Coquelicots.",
                "Les Coquelicots",
            ),
            ("clinique du Pré-Vert, Dr", "Pré-Vert"),
            ("EHPAD Les Tamaris Blancs SIRET", "Les Tamaris Blancs SIRET"),
        ],
        ignores: &[
            "école Primaire",
            "une école publique",
            "le garage du voisin",
        ],
    },
    Rule {
        name: "machine named after its kind",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?:PC|POSTE|SRV|SERVEUR|SERVER|NAS|DC|WKS|WS|LT|LAPTOP|PORTABLE|DESKTOP|PRN|PRINTER|IMPRIMANTE|IMP|FW|SW|SWITCH|AP|RTR|KIOSK|TAB|TPE|CAM|NVR|VM)-[A-Z][A-Z0-9]{2,15}(?:-[A-Z0-9]{1,12}){0,3}(?-u:\b)",
        check: |m| {
            worst(m.value()) >= Piece::Word
                && !m.before(1).starts_with(['-', '_', '/'])
                && !m.after(1).starts_with(['_', '-'])
        },
        finds: &[
            ("from 192.168.7.44 (POSTE-ACCUEIL)", "POSTE-ACCUEIL"),
            ("PRN-AKWA-3 imprime", "PRN-AKWA-3"),
        ],
        ignores: &["SERVER-SIDE", "VM-WEB"],
    },
    Rule {
        name: "package of an application that runs",
        entity: "HOSTNAME",
        pattern: r#"(?i)(?:process|applicationid|application_id|bundle_?id(?:entifier)?|package(?:_?name)?|cmp)["']?[ ]?[:=][ ]?["']?(?P<v>[a-z]{2,4}(?:\.[a-z][a-z0-9_]{1,30}){1,5})(?-u:\b)"#,
        check: |m| {
            let name = m.value().split('.').nth(1).unwrap_or_default();
            explain(&name.to_lowercase()) >= Piece::Unknown
        },
        finds: &[(
            "Process: in.pzhqyps.patient, PID: 6735",
            "in.pzhqyps.patient",
        )],
        ignores: &["package: com.google.gson", "Process: com.android.phone"],
    },
    Rule {
        name: "name of a client at a cloud",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?P<v>[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+){0,3}\.(?:(?:rds|elb|s3|execute-api|cache|es|awsapps|redshift)(?:\.[a-z0-9-]+)?\.amazonaws\.com|awsapps\.com|(?:database|blob\.core|file\.core|queue\.core|vault|servicebus|azurewebsites)\.windows\.net|azurewebsites\.net|cloudapp\.azure\.com|azurecr\.io|vault\.azure\.net|onmicrosoft\.com|sharepoint\.com|atlassian\.net|zendesk\.com|freshdesk\.com|okta\.com|auth0\.com|slack\.com|myshopify\.com|herokuapp\.com|vercel\.app|netlify\.app|run\.app|web\.app|firebaseio\.com|firebaseapp\.com|supabase\.co|fly\.dev|onrender\.com|pages\.dev|workers\.dev|ngrok\.io|ngrok-free\.app|notion\.site|odoo\.com|salesforce\.com|service-now\.com|myworkdayjobs\.com|bamboohr\.com|clever-cloud\.com|cleverapps\.io|scalingo\.io))(?-u:\b)",
        check: |m| worst(m.value().split('.').next().unwrap_or_default()) >= Piece::Word,
        finds: &[
            (
                "DB_HOST=pzhqyps.cluster-c8kx1m.us-east-2.rds.amazonaws.com",
                "pzhqyps.cluster-c8kx1m.us-east-2.rds.amazonaws.com",
            ),
            (
                "https://pzhqyps-orchid.atlassian.net/browse",
                "pzhqyps-orchid.atlassian.net",
            ),
        ],
        ignores: &["https://api.slack.com/x", "https://login.salesforce.com"],
    },
];

/// Stars and enough digits to recognise the number.
fn hidden(value: &str) -> bool {
    let hidden = value.chars().filter(|c| "*xX•".contains(*c)).count();
    let digits = value.chars().filter(char::is_ascii_digit).count();
    let iban = value.starts_with(|c: char| c.is_ascii_uppercase());
    hidden >= 4 && digits >= if iban { 5 } else { 7 }
}

/// Levels and places that some logs write after the hour.
fn is_level(value: &str) -> bool {
    matches!(
        value.to_lowercase().as_str(),
        "info"
            | "warn"
            | "warning"
            | "error"
            | "debug"
            | "trace"
            | "fatal"
            | "notice"
            | "critical"
            | "erreur"
    )
}

#[cfg(test)]
mod tests {
    use super::hidden;

    #[test]
    fn a_hidden_number_keeps_digits() {
        assert!(hidden("4970 10** **** 702*") && !hidden("**** **** **** 0000"));
    }
}
