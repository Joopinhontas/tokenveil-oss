//! References and extensions that people give each other, however they are
//! written: `cus_88213-KLM`, `Dos_7719-Kc`, `poste 214`.

use crate::compound::is_public_model;
use crate::plausible::is_uuid;
use crate::rule::{Match, Rule};
use crate::technical::{explain, Piece};
use crate::words::is_in_dictionary;

/// Words that announce the reference of somebody.
macro_rules! announced {
    ($value:literal) => {
        concat!(
            r"(?i)(?:^|[^\p{L}\p{N}_-])(?:r[ée]f(?:[ée]rence)?s?|reference|referencia|riferimento|referenz|dossier|contrat|contract|contrato|contratto|vertrag|commande|order|bestellung|pedido|ordine|facture|invoice|rechnung|factura|fattura|devis|quote|colis|parcel|paket|shipment|exp[ée]dition|suivi|tracking|livraison|delivery|bon de livraison|num[ée]ro (?:de |d')?client|customer(?: number| no| id| ref)?|client (?:number|no|id|ref)|num[ée]ro d'adh[ée]rent|adh[ée]rent|member(?: no| number| id)?|compte|account|asset|badge|licen[cs]e|licence|po|purchase order|bl|sub|subscription|abonnement|cost[_ ]?cent(?:er|re)|centre de co[ûu]ts?|matricule|policy|police|sinistre|claim|case|file|locker|casier|booking|conf\.?|confirmation(?: code)?|transaction|txn|trace|reservation|r[ée]servation|receipt|re[çc]u|serial|s[ée]rie)(?-u:\b)",
            r"(?: (?:n[°ºo]|no|nr|num[ée]ros?|numbers?|ids?|interne|client))?(?: (?:are|is|est|sont|look like|looks like|ressemble(?:nt)? à|like|such as|comme|of the form|de la forme))?['\x22]?[ ]{0,3}[:=#(]?[ ]{0,2}['\x22`«]?",
            $value
        )
    };
}

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "reference in mixed case after its label",
        entity: "CUSTOMER_REF",
        pattern: announced!(r"(?P<v>[A-Za-z0-9]+(?:[-_/][A-Za-z0-9]+){0,4})(?-u:\b)"),
        check: |m| {
            let value = m.value();
            let both = value.contains(|c: char| c.is_ascii_uppercase())
                && value.contains(|c: char| c.is_ascii_lowercase())
                && value.contains(['-', '_']);
            is_mixed(m, 3) || both && is_mixed(m, 2)
        },
        finds: &[
            ("Commande FRx-20391-b jamais", "FRx-20391-b"),
            ("mon numéro client est Cl-7731.", "Cl-7731"),
            ("sub=sub_legacy_0417 and", "sub_legacy_0417"),
            ("contrat ctr_Morvan-19.", "ctr_Morvan-19"),
            ("licence Lx99-KPLM-27qt,", "Lx99-KPLM-27qt"),
        ],
        ignores: &[
            "order by-2024",
            "file main-2024.rs",
            "case step-001",
            "account sha-1f2e3d",
            "contract v2-0-1",
        ],
    },
    Rule {
        name: "reference with the prefix of its kind",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?P<v>(?i:cus|cust|customer|client|cli|acct|account|sub|ord|order|cmd|commande|dos|dossier|inv|invoice|fac|facture|ctr|contrat|contract|po|shp|ship|lic|emp|pat|patient|mbr|member|adh|pol|clm|bkg|resa|user|usr|tenant|org)[-_][A-Za-z0-9]+(?:[-_][A-Za-z0-9]+){0,3})(?-u:\b)",
        check: |m| is_mixed(m, 4),
        finds: &[
            ("10041,cus_88213-KLM,x", "cus_88213-KLM"),
            ("see Dos_7719-Kc today", "Dos_7719-Kc"),
        ],
        ignores: &["user_2", "order_by_2024", "client-side", "user_id_1234(x)"],
    },
    Rule {
        name: "reference in the field of an object",
        entity: "CUSTOMER_REF",
        pattern: r#"[\x22'](?:ref|reference|[a-zA-Z_]{2,20}_?(?:ref|reference|Ref|Reference)|external_?[iI]d|order_?[iI]d|invoice_?[iI]d|customer_?[iI]d|contract_?[iI]d|client_?[iI]d|booking_?[iI]d)\\?[\x22'][ ]{0,2}:[ ]{0,2}\\?[\x22'](?P<v>[A-Za-z0-9]+(?:[-_/.][A-Za-z0-9]+){1,4})\\?[\x22']"#,
        check: |m| is_mixed(m, 1),
        finds: &[
            (r#"{"ref":"cst_4T7-bodega"}"#, "cst_4T7-bodega"),
            (r#"{"order_id": "kd-88-a"}"#, "kd-88-a"),
        ],
        ignores: &[
            r#"{"ref": "v2-beta"}"#,
            r#"{"ref": "refs/heads/main"}"#,
            r#"{"ref": "main-2024"}"#,
        ],
    },
    Rule {
        name: "code given digit by digit",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:pin|code|passcode|digicode|password|mot de passe|combination|combinaison|contraseña|clave|kennwort)(?: (?:is|est|es|ist|c'est))?[ ]?:? (?P<v>\d(?:[ -]\d){3,7})(?-u:\b)",
        check: |_| true,
        finds: &[
            ("voicemail pin: 4 1 1 2", "4 1 1 2"),
            ("le code est 5-0-2-9-1", "5-0-2-9-1"),
        ],
        ignores: &["code: 1 2 3", "codes 4 1 1 2"],
    },
    Rule {
        name: "password of a pair in a setting",
        entity: "PASSWORD",
        pattern: r"(?i)(?:basic_?auth|auth|credentials?|creds|user_?pass|login|htpasswd|userpwd)(?:_[a-z]+)?[\x22']?[ ]?[=:][ ]?[\x22']?[a-z][\w.@-]{1,}:(?P<v>[^\s:\x22'/@{}$<>]{6,60})(?:[\x22'\s,;]|$)",
        check: |m| crate::plausible::looks_like_password(m.value()),
        finds: &[("BASIC_AUTH=vidonne:{p12}", "{p12}")],
        ignores: &["auth: module:function", "login: user:name"],
    },
    Rule {
        name: "account and password of an Oracle client",
        entity: "PASSWORD",
        pattern: r"(?:thin:|(?:sqlplus|sqlldr|expdp|impdp|exp|imp|rman)(?:\.exe)? (?:-\w+ )*[\x22']?)[\w.$#-]{2,}/(?P<v>[^\s@/\x22'<>{}]{3,60})[\x22']?@",
        check: |_| true,
        finds: &[("jdbc:oracle:thin:gest/{p12}@//ora:1521/X", "{p12}")],
        ignores: &["exp a/b"],
    },
    Rule {
        name: "combination of a lock",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:combo|combination|combinaison|cadenas|padlock|digicode|gate code|door code|lock code|alarm code|code (?:du |de la |de l'|d')?(?:portail|portillon|porte|garage|alarme|immeuble|coffre|cadenas|bo[iî]te [àa] cl[ée]s?|local|cave|entr[ée]e))(?:[ ]?(?:is|est|=|:|->|c'est|now|maintenant|devient|passe à|changed to)){0,2}[ ]{0,2}(?P<v>\d{1,2}(?:[-. ]\d{1,2}){2,3}|#?\d{3,6}[A-F]?[#*]?)(?:[^\p{L}\p{N}-]|$)",
        check: |m| !m.after(8).trim_start().starts_with(['€', '$', 'h', '%']),
        finds: &[
            ("locker 88, combo 12-30-07", "12-30-07"),
            ("gate code is #7742 ok", "#7742"),
            ("code du portail : 3305", "3305"),
        ],
        ignores: &["combo 12€", "combination 12 34"],
    },
    Rule {
        name: "extension of a phone in a journal",
        entity: "PHONE_NUMBER",
        pattern: r"(?-u:\b)(?:SIP|PJSIP|IAX2|SCCP|DAHDI|Local|Agent)/(?P<v>\d{2,6})(?:[-@,/)\s]|$)",
        check: |_| true,
        finds: &[("-- SIP/0247-000012a1 is", "0247")],
        ignores: &["SIP/2.0 200 OK"],
    },
    Rule {
        name: "number of a file or a complaint",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?:^|[^\p{L}\p{N}_-])(?:demande|r[ée]clamation|requ[êe]te|dossier|sav|fall|vorgang|caso|chamado|pratica|zgłoszenie)[ ]?(?:n[°ºo] ?|no\.? |num[ée]ro |number |nr\.? |id )?(?P<v>#?\d{5,9})(?-u:\b)",
        check: |m| {
            m.value().starts_with('#') || m.before(6).ends_with(['°', 'º', 'o', 'r', '.', 'd', ' '])
        },
        finds: &[
            ("(Pharmacie), dossier #48122", "#48122"),
            ("réclamation n° 7731204 du", "7731204"),
        ],
        ignores: &["see issue #48122", "dossier #12"],
    },
    Rule {
        name: "extension of a phone",
        entity: "PHONE_NUMBER",
        pattern: r"(?i)(?:^|[^\p{L}\p{N}_-])(?:poste|ext\.?|extension|phone_ext|interne|durchwahl|nebenstelle|anexo|interno|toestel|ramal|wewn\.)[ ]?(?:n[°o] ?)?[:#]?[ ]?(?P<v>\d{2,5})(?-u:\b)",
        check: |m| {
            !m.after(3).starts_with(['.', '/', '-', '%', ':'])
                && !m.after(12).trim_start().starts_with(['€', 'h', 'm'])
                && !m.preceded_by(30, &["file", "fichier", "budget", "postgres"])
        },
        finds: &[
            ("appelle le poste 214 si", "214"),
            ("Goulven (ext. 417)", "417"),
        ],
        ignores: &["poste 12 €", "extension .12", "ext 1.2"],
    },
    Rule {
        name: "password beside an account in a document",
        entity: "PASSWORD",
        pattern: r"(?i)(?:comptes?|accounts?|login|log in|users?|identifiants?|utilisateurs?|acc[èe]s|access|credentials|konto|zugang|cuenta|utente)(?-u:\b)[^`\n]{0,40}`[^`\n]{2,60}`[ ]?(?:/|:|,|\||et|and|with|avec|mot de passe|password)[ ]?`(?P<v>[^`\s]{4,60})`",
        check: |m| crate::plausible::looks_like_password(m.value()),
        finds: &[("Le compte est `ada` / `{p12}`.", "{p12}")],
        ignores: &["the user `ada` and `postgres`"],
    },
    Rule {
        name: "company in the package of a program",
        entity: "ORGANIZATION",
        pattern: r"(?:^|[\s(\[\x22'=/:,])(?:com|org|net|fr|de|eu|ch|be|it|es|nl|uk|ca|at|se|dk|no|pl|pt|co|io|c|f|o|d)\.(?P<v>[a-z][a-z0-9]{3,30})\.(?:[a-z]\w*\.)*[A-Za-z]\w+",
        check: |m| {
            #[rustfmt::skip]
            const VENDORS: &[&str] = &[
                "fasterxml", "squareup", "zaxxer", "netflix", "jetbrains", "projectlombok", "hibernate", "springframework", "mockito", "junit", "slf4j", "logback", "typesafe",
                "datadog", "newrelic", "liquibase", "flywaydb", "quarkus", "micronaut", "vaadin", "jayway", "bouncycastle", "glassfish", "wildfly", "jboss", "aspectj",
                "reactivestreams", "vertx", "ktor", "lettuce", "netty", "grpc", "rabbitmq", "confluent", "elasticsearch", "opensearch", "datastax", "mapstruct", "jooq", "mybatis",
                "thymeleaf", "eclipse", "codehaus", "assertj", "hamcrest", "powermock", "testcontainers", "wiremock", "swagger", "springdoc", "smallrye", "resilience4j", "bumptech",
                "airbnb", "facebook", "twitter", "shopify", "atlassian", "oracle", "microsoft", "github", "sonatype", "jfrog", "snakeyaml", "yaml", "xerial", "postgresql",
            ];
            explain(m.value()) >= Piece::Unknown && !VENDORS.contains(&m.value())
        },
        finds: &[
            ("ERROR c.pzhqyps.billing.InvoiceService - x", "pzhqyps"),
            ("at com.pzhqyps.Main.run", "pzhqyps"),
        ],
        ignores: &["at com.google.common.Foo", "org.springframework.boot.Run"],
    },
    Rule {
        name: "code of a booking in letters",
        entity: "CUSTOMER_REF",
        pattern: r"(?:[Dd]ossier|[Rr][ée]servation|[Bb]ooking|[Rr]eservation|[Pp][Nn][Rr]|[Rr]ecord locator|[Bb]uchungscode|[Cc]onfirmation)(?: (?:code|ref|reference|n°|no|est|is))?[ :#]{1,2}(?P<v>[A-Z]{5,8})(?-u:\b)",
        check: |m| {
            let lower = m.value().to_lowercase();
            explain(&lower) >= Piece::Unknown && !is_in_dictionary(&lower)
        },
        finds: &[("dossier QZXKLM au nom", "QZXKLM")],
        ignores: &["dossier MEDICAL", "booking SYSTEM"],
    },
];

/// Letters and `least` digits, in an order that no version, hash, date or name
/// of code has.
fn is_mixed(m: &Match, least: usize) -> bool {
    let value = m.value();
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let letters = value.bytes().filter(u8::is_ascii_alphabetic).count();
    let groups: Vec<&str> = value.split(['-', '_', '/']).collect();
    let number = |group: &str| group.bytes().filter(u8::is_ascii_digit).count();
    let longest = groups.iter().map(|group| number(group)).max().unwrap_or(0);
    let hexadecimal =
        value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && digits + letters >= 7;
    let hash = matches!(
        groups[0].to_lowercase().as_str(),
        "sha" | "md5" | "sha256" | "sha1" | "rev" | "commit" | "build"
    );
    let version = groups[0].len() > 1
        && groups[0].starts_with(['v', 'V'])
        && groups[0][1..].bytes().all(|b| b.is_ascii_digit());
    let year = groups.iter().all(|group| {
        number(group) == 0
            || group.len() == 4 && (group.starts_with("19") || group.starts_with("20"))
    });
    let rank = groups
        .iter()
        .all(|group| number(group) == 0 || group.starts_with('0') && group.len() == 3);
    let next = m.after(3);
    digits >= least
        && letters >= 1
        && longest >= least.min(3)
        && value.len() <= 40
        && !hexadecimal
        && !version
        && !hash
        && !year
        && !rank
        && !is_uuid(value)
        && !is_public_model(value)
        && !next.starts_with(['(', '[', '='])
        && !(next.starts_with('.') && next[1..].starts_with(|c: char| c.is_ascii_alphanumeric()))
        && m.is_whole()
}
