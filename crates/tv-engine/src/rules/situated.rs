//! Values told by what stands right before them, or by a shape nothing else
//! has: the answer of a command, the number of a company register, the key of
//! a product, the name somebody goes by.

use crate::generic::{is_country, is_thing_named};
use crate::hosts::is_public;
use crate::lexicon::is_given;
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

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "answer of whoami",
        entity: "SYSTEM_USER",
        pattern: r"(?m)^[^\n]{0,60}[$%>#] ?(?:whoami|id -un|logname)[ \t]*\r?\n(?:[\w.-]+\\)?(?P<v>[A-Za-z][\w.-]{1,})[ \t]*$",
        check: |m| !matches!(m.value(), "root" | "ubuntu" | "admin" | "user"),
        finds: &[
            ("$ whoami\nbertille\n$ ls", "bertille"),
            ("C:\\Users\\x> whoami\ncorp\\hbonnard", "hbonnard"),
        ],
        ignores: &["$ whoami\nroot\n", "# whoami and why\nThis file"],
    },
    Rule {
        name: "answer of hostname",
        entity: "HOSTNAME",
        pattern: r"(?m)^[^\n]{0,60}[$%>#] ?(?:hostname(?: -[fsA])?|uname -n)[ \t]*\r?\n(?P<v>[A-Za-z][\w.-]{2,})[ \t]*$",
        check: |m| m.value() != "localhost",
        finds: &[("$ hostname\nvm-bertille-dev\n$ uname", "vm-bertille-dev")],
        ignores: &["$ hostname\nlocalhost\n"],
    },
    Rule {
        name: "machine named after its role and its place",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)(?P<v>(?:LAP|LT|LTP|PC|WKS|DESK|DSK|SRV|VM|PRN|IMP|MAC|NB|TAB|POS|KIOSK)-[A-Z0-9]{2,12}(?:-[A-Z0-9]{1,12}){0,3})(?-u:\b)",
        check: |m| digits(m.value()) >= 2 && !m.before(1).ends_with(['-', '/', '_']),
        finds: &[("can't log on LAP-FIN-0093, AD", "LAP-FIN-0093")],
        ignores: &["PC-GAMING", "a TAB-SEPARATED file"],
    },
    Rule {
        name: "host in the settings of a service",
        entity: "HOSTNAME",
        pattern: r#"(?i)(?-u:\b)(?:(?:server_name|servername|serveralias) +|proxy_pass https?://|(?:smtp_host|mail_host|relayhost|db_host|hostname|host)["']?(?: ?[:=] ?)["'\[]?)(?P<v>[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+){1,5}\.[a-z]{2,12})(?-u:\b)"#,
        check: |m| {
            // `Host: shop.example.fr` in a request, the public face of a site.
            const FACES: &[&str] = &[
                "www", "api", "cdn", "static", "assets", "app", "docs", "blog", "shop", "store",
                "auth", "login", "account", "accounts", "id", "status", "img", "media",
            ];
            let face = m
                .value()
                .split('.')
                .next()
                .unwrap_or_default()
                .to_lowercase();
            !is_public(m.value())
                && !FACES.contains(&face.as_str())
                && !m.before(200).contains("HTTP/")
                && !m.after(1).starts_with(['(', '_', '@'])
                && !["com", "js", "json", "py", "local"].contains(&m.value())
        },
        finds: &[
            ("smtp:\n  host: mx2.corp-delmas.fr\n", "mx2.corp-delmas.fr"),
            (
                "server_name intranet.mairie-plouvien.fr;",
                "intranet.mairie-plouvien.fr",
            ),
        ],
        ignores: &[
            "host: api.github.com",
            "host = os.environ.get('HOST')",
            "host: request.url",
        ],
    },
    Rule {
        name: "address of a tool of the house",
        entity: "HOSTNAME",
        pattern: r"(?i)://(?P<v>(?:intranet|extranet|nexus|jenkins|gitlab|grafana|kibana|sonar|artifactory|harbor|registry|vault|vpn|sso|erp|crm|sirh|paie|rh|ged|owa|webmail|nas|nextcloud|jira|wiki|backup|preprod|staging|recette|uat|dev)[a-z0-9-]*\.[a-z0-9-]+(?:\.[a-z0-9-]+){0,3}\.[a-z]{2,12})(?-u:\b)",
        // Public projects have their forge too: gitlab.gnome.org.
        check: |m| !is_public(m.value()) && !m.value().ends_with(".org"),
        finds: &[(
            "curl https://nexus.lab-morvan.fr/repository/raw/",
            "nexus.lab-morvan.fr",
        )],
        ignores: &[
            "https://gitlab.gnome.org/x",
            "https://registry.npmjs.org/x",
            "https://www.lemonde.fr/rh",
        ],
    },
    Rule {
        name: "name of a wireless network",
        entity: "HOSTNAME",
        pattern: r#"(?i)(?-u:\b)(?:ssid|essid)["']?(?: ?[:=] ?| (?:est|is|c'est) )["'«]? ?(?P<v>[\p{L}\d][\p{L}\d_.-]{3,31}(?: [\p{Lu}\d][\p{L}\d_.-]{0,20}){0,2})"#,
        check: |m| !is_reference(m.value()) && !is_in_dictionary(&m.value().to_lowercase()),
        finds: &[("[wifi]\nssid=Famille-Kerbrat\npsk=", "Famille-Kerbrat")],
        ignores: &["ssid: string", "ssid=$SSID"],
    },
    Rule {
        name: "password after the user of a network drive",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)net use [^\n]{0,80}/user:\S+ (?P<v>[^\s/*]\S{3,63})",
        check: |m| !is_reference(m.value()),
        finds: &[("net use Z: \\\\S\\p /user:D\\h {p14}", "{p14}")],
        ignores: &[
            "net use Z: \\\\S\\p /user:D\\h /persistent:yes",
            "net use Z: /user:D\\h *",
        ],
    },
    Rule {
        name: "company named after its legal form",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?:SCI|SARL|SASU|SAS|EURL|SNC|SELARL|GAEC|EARL|SCP|S\.A\.R\.L\.) (?P<v>\p{Lu}[\p{L}'’-]+(?: (?:(?:&|et|de|du|des|la|le|les|d'|l') ?){0,2}\p{Lu}[\p{L}'’-]+){0,4})",
        check: |m| {
            const FORMS: &[&str] = &[
                "SCI", "SARL", "SASU", "SAS", "EURL", "SNC", "SA", "SCOP", "TVA", "IS", "IR",
            ];
            let first = m.value().split(' ').next().unwrap_or_default();
            let words = m.value().split(' ').count();
            !FORMS.contains(&first) && (words >= 2 || !is_in_dictionary(&first.to_lowercase()))
        },
        finds: &[
            (
                "de la part de SCI LES TILLEULS BLEUS, réf",
                "LES TILLEULS BLEUS",
            ),
            ("la SARL Kervella et Fils a", "Kervella et Fils"),
        ],
        ignores: &["SARL ou SAS ?", "une SAS Capital 1 €", "SARL, SAS, SA"],
    },
    Rule {
        name: "number in the register of companies",
        entity: "COMPANY_ID",
        pattern: r"(?-u:\b)(?:RCS|R\.C\.S\.|SIREN|siren|Siren|RC|KvK|HRB|HRA)(?: (?:de )?\p{Lu}[\p{L}-]+)?(?: ?[:n°º]+)? ?(?P<v>[AB]? ?\d{3}[ .]?\d{3}(?:[ .]?\d{2,3})?)(?-u:\b)",
        check: any,
        finds: &[
            ("Ombrelle & Fils (RCS 812 447 093)", "812 447 093"),
            ("RCS Grenoble 812447093", "812447093"),
        ],
        ignores: &["RCS 2026", "HRB 12"],
    },
    Rule {
        name: "name somebody goes by",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?:(?:un|une|a) certaine?|nommée?|prénommée?|surnommée?|dénommée?|alias|dite?|nicknamed|goes by|known as|s'appelle|m'appelle|je m'appelle|my name is|named after me,|called) (?P<v>\p{Lu}[\p{L}'’-]*\p{Ll}(?: \p{Lu}[\p{L}'’-]*\p{Ll}){0,2})",
        check: |m| {
            let first = m.value().split(' ').next().unwrap_or_default();
            let lower = first.to_lowercase();
            !TECHNOLOGY.contains(&lower.as_str())
                && !is_thing_named(
                    m.before(60).trim_end_matches(|c: char| !c.is_whitespace()),
                    &lower,
                )
                && !is_country(m.value())
                && (is_given(first) || !is_in_dictionary(&lower))
                && !m.before(12).contains("fichier")
                && (is_given(first) || !m.text[..m.range.start].ends_with("called "))
        },
        finds: &[
            ("son voisin du 4e, un certain Bébert.", "Bébert"),
            ("le nommé Auguste Vial a", "Auguste Vial"),
        ],
        ignores: &[
            "a certain Amount of",
            "a tool called Terraform",
            "a book called Emma-like",
        ],
    },
    Rule {
        name: "account with a number behind",
        entity: "SYSTEM_USER",
        pattern: r"(?:^|[\s:(,«\x22])(?P<v>[A-Za-z][\w.]{1,}#\d{4})(?-u:\b)",
        check: |m| !m.value().starts_with("issue") && !m.value().starts_with("PR#"),
        finds: &[("Discord: kestrel_77#4410 and", "kestrel_77#4410")],
        ignores: &["see repo/app#4410", "issue#4410"],
    },
    Rule {
        name: "account announced by its network",
        entity: "SYSTEM_USER",
        pattern: r"(?i)(?-u:\b)(?:insta|instagram|ig|snap|snapchat|tiktok|twitter|telegram|twitch|threads|bluesky|mastodon|signal|discord|skype|pseudo)(?: (?:is|est|c'est|handle|account|compte))?[ :=]{1,3}(?P<v>@[\w.]{3,}\w)",
        check: any,
        finds: &[("and insta @lou.in.lisbon keep", "@lou.in.lisbon")],
        ignores: &["telegram bot", "insta post"],
    },
    Rule {
        name: "key of a product",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)(?P<v>[A-Z0-9]{5}(?:-[A-Z0-9]{5}){2,4})(?-u:\b)",
        check: |m| {
            digits(m.value()) >= 2
                && capitals(m.value()) >= 4
                && !m.before(1).ends_with(['-', '_'])
                && !m.after(1).starts_with(['-', '_'])
        },
        finds: &[("for Ori: 4XK9Q-7HZPL-MM2RT, don't", "4XK9Q-7HZPL-MM2RT")],
        ignores: &["XXXXX-XXXXX-XXXXX", "12345-67890-12345"],
    },
    Rule {
        name: "docket of a court",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?P<v>(?:\d:)?\d{2}-(?:cv|cr|md|mc|bk|ap)-\d{3,6}(?:-[A-Z]{2,4})?)(?-u:\b)",
        check: any,
        finds: &[("Case no. 3:24-cv-01187, Hollis", "3:24-cv-01187")],
        ignores: &["24-bit", "10-ap-2"],
    },
    Rule {
        name: "organisation in a directory",
        entity: "HOSTNAME",
        pattern: r"(?i)(?-u:\b)dc=(?P<v>[a-z0-9][a-z0-9-]{2,40}),dc=[a-z]{2,12}(?-u:\b)",
        check: |m| {
            !matches!(
                m.value().to_lowercase().as_str(),
                "example" | "corp" | "domain" | "test" | "acme" | "company"
            )
        },
        finds: &[("cn=svc,ou=apps,dc=valcourt,dc=lan", "valcourt")],
        ignores: &["dc=example,dc=com"],
    },
    Rule {
        name: "password after the name of the network",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:wi-?fi|wlan|ssid|r[ée]seau)(?: is| est| :|:)? ?["'«“]?[\p{L}\d][\p{L}\d_. -]{2,30}["'»”]? ?(?:/|,|\(|:|->) ?(?:pass|mdp|pw)? ?:? ?(?P<v>[^\s,;)"']{8,63})"#,
        check: |m| {
            digits(m.value()) >= 1
                && !m.value().starts_with("802.")
                && looks_like_password(m.value())
                && !is_reference(m.value())
        },
        finds: &[("wifi 'CasaMarisela' / {w20}, 3rd", "{w20}")],
        ignores: &["wifi network / 802.11ax", "wifi lent, box redémarrée"],
    },
    Rule {
        name: "passenger, surname first",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?:(?:MR|MRS|MS|MISS|MSTR|M|MME|DR|[Pp]assenger|[Pp]assager|[Nn]ame|[Nn]om|[Pp]ax|PAX)[ :]{1,2})(?P<v>\p{Lu}{2,20}/\p{Lu}{2,20}(?: \p{Lu}{2,15})?)(?-u:\b)",
        check: |m| m.value() != "TCP/UDP",
        finds: &[("on ticket MR OSEI/KWAME, PNR", "OSEI/KWAME")],
        ignores: &["name TCP/UDP", "AC/DC"],
    },
    Rule {
        name: "firm named after its partners",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?P<v>\p{Lu}[\p{L}'’-]+(?:, \p{Lu}[\p{L}'’-]+)?,? (?:&|and|et|und|y|e) \p{Lu}[\p{L}'’-]+ (?:Conveyancing|Solicitors|Lawyers|Attorneys|Architects|Accountants|Associates|Partners|Consulting|Avocats|Architectes|Notaires|Associés|Rechtsanwälte|Abogados|Plumbing|Builders|Roofing|Bakery|Dental|Veterinary|Surveyors|Realty|Insurance|Interiors))(?-u:\b)",
        check: any,
        finds: &[(
            "Poppy\nAshdown & Lisle Conveyancing",
            "Ashdown & Lisle Conveyancing",
        )],
        ignores: &["R&D Partners"],
    },
    Rule {
        name: "file of somebody, with slashes",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?P<v>[A-Z]{2,8}/\d{3,7}/[A-Z0-9]{1,6})(?-u:\b)",
        check: |m| !m.before(1).ends_with(['/', '.']) && !m.after(1).starts_with('/'),
        finds: &[("the same file, HOME/2291/LK.", "HOME/2291/LK")],
        ignores: &["ISO/IEC 27001", "/HOME/2291/LK"],
    },
    Rule {
        name: "reservation confirmed under a code",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:conf|confirmation|conf\.|booking|reservation|r[ée]servation|r[ée]sa|carte (?:de )?(?:biblioth[èe]que|fid[ée]lit[ée]|transport|membre)|library card)(?: ?(?:no|n°|nr|number|num[ée]ro|code|ref|#))?[ :.]{1,3}(?P<v>(?-i:[A-Z0-9]{2,}(?:-[A-Z0-9]{2,}){0,2}))(?-u:\b)",
        check: |m| digits(m.value()) >= 2 && m.value().len() >= 6,
        finds: &[
            ("under Okonjo, conf HMX48821Q\n", "HMX48821Q"),
            ("une carte de bibliothèque 20418-77 et", "20418-77"),
        ],
        ignores: &["booking 12 rooms", "reservation 2026"],
    },
];
