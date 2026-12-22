//! Values that no word of the sentence explains, told by the sign, the folder
//! or the form they come with: `n° 4417`, `/patients/8820417/`, the sixteen
//! random characters of a link, the name in front of `<ada@...>`.

use crate::generic::is_country;
use crate::handles::is_unknown_account;
use crate::hosts::is_public;
use crate::keys::is_shared_account;
use crate::lexicon::{is_family, is_given};
use crate::names::TECHNOLOGY;
use crate::plausible::{is_reference, is_uuid, looks_generated};
use crate::rule::{any, Match, Rule};
use crate::technical::{explain, Piece};
use crate::words::is_in_dictionary;

fn digits(value: &str) -> usize {
    value.bytes().filter(u8::is_ascii_digit).count()
}

fn lower(value: &str) -> bool {
    value.contains(|c: char| c.is_ascii_lowercase())
}

fn upper(value: &str) -> bool {
    value.contains(|c: char| c.is_ascii_uppercase())
}

fn is_year(value: &str) -> bool {
    value.len() == 4 && (value.starts_with("19") || value.starts_with("20"))
}

/// The words on the left, the nearest first.
fn words_before(m: &Match, most: usize) -> Vec<String> {
    let line = m.before(80).rsplit('\n').next().unwrap_or_default();
    line.split(|c: char| !c.is_alphabetic())
        .filter(|word| word.chars().count() > 1)
        .rev()
        .take(most)
        .map(str::to_lowercase)
        .collect()
}

/// Laws, tasks and parts of a document have numbers that everybody can read.
fn is_number_of_a_thing(m: &Match) -> bool {
    #[rustfmt::skip]
    const THINGS: &[&str] = &[
        "loi", "law", "act", "article", "articles", "art", "décret", "decret", "arrêté", "ordonnance", "règlement", "regulation", "directive", "section", "chapter", "chapitre", "annexe", "page", "figure", "table", "tableau",
        "issue", "issues", "pr", "prs", "mr", "pull", "request", "merge", "fix", "fixes", "fixed", "close", "closes", "closed", "resolves", "commit", "bug", "epic", "sprint", "story", "task", "tâche", "ticket", "tickets", "jira",
        "version", "release", "build", "port", "ligne", "line", "row", "step", "étape", "question", "exercice", "exercise", "volume", "tome", "episode", "épisode", "chaîne", "channel", "top", "rank", "rang", "lot", "batch", "gene", "color", "colour", "couleur",
        "model", "modèle", "part", "pièce", "sku", "erreur", "error", "norme", "norm", "standard", "bulletin", "convention", "formulaire", "form", "cerfa",
    ];
    words_before(m, 2)
        .iter()
        .any(|word| THINGS.contains(&word.as_str()))
}

/// Letters of both cases and digits, as no word and no name of code mixes
/// them.
fn is_random(value: &str) -> bool {
    let changes = value
        .as_bytes()
        .windows(2)
        .filter(|pair| pair[0].is_ascii_digit() != pair[1].is_ascii_digit())
        .count();
    digits(value) >= 1 && lower(value) && upper(value) && changes >= 2
}

/// `jfontaine974`: an initial and a surname, or a first name, then a number.
fn is_named_account(m: &Match) -> bool {
    let value = m.value();
    let letters = value.trim_end_matches(|c: char| c.is_ascii_digit());
    let initial = letters.len() >= 6
        && letters.get(1..).is_some_and(|name| {
            is_family(name) && !is_in_dictionary(name) || name.len() >= 7 && is_family(name)
        });
    let code = m.before(1).ends_with(['.', '/', '$', '-', '_', '#', '<'])
        || m.after(1)
            .starts_with(['(', '=', '/', '_', '-', '[', ':', '.'])
            && !m.after(2).ends_with([' ', '\n'])
            && m.after(2).len() > 1;
    let first = letters.len() >= 5 && is_given(letters) && !is_in_dictionary(letters);
    !code && (initial || first) && is_unknown_account(value)
}

/// What stands before an address in angle brackets is who writes there.
fn is_writer(m: &Match) -> bool {
    let value = m.value();
    let lower = value.to_lowercase();
    let words: Vec<&str> = value.split(' ').collect();
    let machine = value.contains('[')
        || m.after(24).to_lowercase().contains("noreply")
        || m.after(24).to_lowercase().contains("no-reply")
        || lower
            .split(['-', ' ', '_'])
            .any(|word| matches!(word, "bot" | "mailer" | "daemon"));
    let known = words.iter().all(|word| {
        let word = word.to_lowercase();
        TECHNOLOGY.contains(&word.as_str()) || is_in_dictionary(&word) && !is_given(&word)
    });
    !machine && !known && !is_shared_account(&lower) && !is_country(value)
}

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "identifier of a tenant of a cloud",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?:tenant|subscription|directory|client|customer|organi[sz]ation|billing|account)[_ -]?id(?-u:\b)[^\n]{0,24}\n?[\x22' :=]{0,4}(?P<v>[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})",
        check: |m| digits_of_uuid(m.value()) > 4,
        finds: &[(
            "az account show --query tenantId\n\"5c7d2e13-8a4f-4b6c-9d71-1e2f3a4b5c6d\"",
            "5c7d2e13-8a4f-4b6c-9d71-1e2f3a4b5c6d",
        )],
        ignores: &["tenantId: 00000000-0000-0000-0000-000000000000"],
    },
    Rule {
        name: "project of a cloud",
        entity: "HOSTNAME",
        pattern: r"(?:Deploying to '|/projects?/|hosting\[|[ ]--project[ =]|Now using project |Using project |project: )(?P<v>[a-z][a-z0-9]*(?:-[a-z0-9]+){1,6})(?:['\]\s/:.\x22]|$)",
        check: |m| {
            crate::compound::worst(m.value()) >= Piece::Unknown
                || m.before(14).ends_with("Deploying to '")
        },
        finds: &[(
            "=== Deploying to 'moulin-des-sources-prod'...",
            "moulin-des-sources-prod",
        )],
        ignores: &["/project/my-app/overview", "--project test-app "],
    },
    Rule {
        name: "short extension of somebody",
        entity: "PHONE_NUMBER",
        pattern: r"(?i)(?:^|[ ,(])(?:ext\.?|extension|poste|durchwahl) ?(?P<v>\d{3})(?:[.,;)\s]|$)",
        check: |m| !m.before(24).to_lowercase().contains("file"),
        finds: &[("Ask for Ines, ext 318.", "318")],
        ignores: &["extension 12", "file ext 318"],
    },
    Rule {
        name: "other party of a business",
        entity: "ORGANIZATION",
        pattern: r"(?:(?i:(?:work(?:s|ed|ing)?|job|employed) (?:at|for|by)|on behalf of|(?:quote|invoice|proposal|contract) (?:for|to|with)|sale (?:of [^.\n]{2,40} )?to|(?:our|my) (?:client|customer|supplier|employer|landlord)|travaill(?:e|es|ent|ait|ais|é) (?:chez|pour)|(?:devis|facture|proposition|contrat|avenant) (?:pour|à|avec|chez)|embauchée? (?:chez|par)|(?:notre|mon|le|du) (?:client|fournisseur|prestataire|bailleur|employeur)|assistante? (?:de|du|chez))) (?P<v>\p{Lu}[\p{L}\d'’&-]+(?: (?:(?:de|du|des|la|le|les|et|and|of|the|&) )?\p{Lu}[\p{L}\d'’&-]+){0,3})",
        check: |m| {
            let value = m.value();
            let lower = value.to_lowercase();
            let first = lower.split(' ').next().unwrap_or_default();
            !is_country(value)
                && !crate::lexicon::is_town(value)
                && !crate::generic::is_common_body(value)
                && !TECHNOLOGY.contains(&lower.as_str())
                && !is_thing_of_trade(first)
                && lower != "the"
                && !is_somebody_named(m)
        },
        finds: &[
            ("sale of the mill to The Beacon.", "The Beacon"),
            ("Contrat avec Aubrac Bois, signé", "Aubrac Bois"),
            ("Devis pour Le Phare : 12 cloisons", "Le Phare"),
            ("I work at Mercator and my manager", "Mercator"),
        ],
        ignores: &[
            "work for Germany",
            "facture pour Monday",
            "travaille pour lui",
            "contract for IT",
            "Contrat avec Aline Aubrac",
            "travaille chez Irène Izoard depuis mai",
        ],
    },
    Rule {
        name: "who owes money",
        entity: "PERSON",
        pattern: r"(?m)(?:^|[.!?:;] )(?P<v>\p{Lu}\p{Ll}[\p{L}'’-]{2,24}(?: \p{Lu}[\p{L}'’-]{2,24})?) (?:(?:nous |me )?doit (?:encore |toujours )?(?:\d|un |une |deux |trois |quatre |cinq |six |des )|(?:still )?owes |n['’]a (?:toujours |encore )?(?:pas |rien )(?:encore |toujours )?(?:payé|réglé)|(?:has not|hasn['’]t) paid)",
        check: |m| {
            let value = m.value();
            let lower = value.to_lowercase();
            lower
                .split(' ')
                .all(|part| !crate::words::is_in_dictionary(part))
                && !is_country(value)
                && !TECHNOLOGY.contains(&lower.as_str())
                && !crate::lexicon::is_public_name(&lower)
        },
        finds: &[
            ("Brévenard doit encore deux loyers.", "Brévenard"),
            ("Hi. Quilleran hasn't paid since May", "Quilleran"),
        ],
        ignores: &[
            "Chaque agent doit un rapport",
            "Tout doit être prêt",
            "Germany owes nothing",
        ],
    },
    Rule {
        name: "passenger as airlines write names",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?P<v>[A-Z][A-Z'-]{1,24}/[A-Z][A-Z-]{1,24}(?: [A-Z]{2,20})? ?(?:MR|MS|MRS|MISS|MSTR|DR))(?-u:\b)",
        check: |m| {
            // "latency of GET/POST MS"
            let verbs = ["GET/", "PUT/", "POST/", "HEAD/", "TCP/", "UDP/"];
            !verbs.iter().any(|verb| m.value().starts_with(verb))
        },
        finds: &[("Boarding: ADEYEMI/FOLAKE MRS  flight", "ADEYEMI/FOLAKE MRS")],
        ignores: &["GET/POST MS", "TCP/UDP"],
    },
    Rule {
        name: "number of a traveller",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:ff|ffp|frequent flyer|flying blue|miles ?& ?more|skywards|avantages|bahncard|oyster|navigo)(?: ?(?:no|n°|number|card|carte))?[ :#]{1,3}(?P<v>(?-i:[A-Z]{2} ?)?\d{3}(?:[ -]?\d{2,4}){2,3})(?-u:\b)",
        check: |m| digits(m.value()) >= 8,
        finds: &[("PNR Q7, FF KQ 417 220 983", "KQ 417 220 983")],
        ignores: &["FF 417"],
    },
    Rule {
        name: "machine in the prompt of a terminal",
        entity: "HOSTNAME",
        pattern: r"(?m)^[ \t]*(?:\(\w+\) )?\[?[a-z_][\w.-]{1,31}@(?P<v>[A-Za-z][\w-]{2,40})(?:\.[\w.-]+)?[: ][~/][^\s$#%]{0,80}\]?[ ]?[$#%][ ]",
        check: |m| {
            !matches!(
                m.value(),
                "localhost"
                    | "host"
                    | "server"
                    | "machine"
                    | "hostname"
                    | "archlinux"
                    | "ubuntu"
                    | "debian"
                    | "fedora"
                    | "raspberrypi"
                    | "kali"
            )
        },
        finds: &[("odile@meadow-nas:~ $ ls", "meadow-nas")],
        ignores: &["user@host:~$ ls", "pi@raspberrypi:~ $ ls"],
    },
    Rule {
        name: "site in the error of a web server",
        entity: "HOSTNAME",
        pattern: r"(?:, server: |, host: \x22|\[vhost |ServerName |server_name )(?P<v>[a-z0-9][a-z0-9-]*\.[a-z0-9.-]{2,60})(?:[,;\s\x22\]]|$)",
        check: |m| !is_public(m.value()) && !m.value().starts_with("www.example"),
        finds: &[(
            "client: x, server: maison-tilleul.fr, request",
            "maison-tilleul.fr",
        )],
        ignores: &[", server: localhost, request", "server_name example.com;"],
    },
    Rule {
        name: "number of an order in its field",
        entity: "CUSTOMER_REF",
        pattern: r#"(?i)["'](?:order|invoice|customer|client|account|acct|patient|member|contract|policy|claim|booking|reservation|employee|subscriber|commande|facture|dossier|contrat|adherent)[_ -]?(?:number|no|num|nr|id|ref|reference)?["'] ?[:=] ?["']?(?P<v>\d{5,18})["']?(?:[,}\s\]]|$)"#,
        check: any,
        finds: &[("{\"order_number\": 30517, \"x\"", "30517")],
        ignores: &["\"order\": 12", "\"account\": 100"],
    },
    Rule {
        name: "secret word of a bank",
        entity: "PASSWORD",
        pattern: r"(?i)(?:memorable (?:word|place|name)|security (?:answer|word)|secret (?:answer|word)|safe ?word|mother's maiden name|mot secret|réponse secrète|nom de jeune fille de (?:ma|sa|votre) mère|palabra secreta|passphrase)(?: (?:is|est|es) | ?[:=] ?)[\x22«']?(?P<v>\p{L}[\p{L}\d'’-]{2,30})",
        check: |m| {
            !matches!(
                m.value().to_lowercase().as_str(),
                "the"
                    | "for"
                    | "and"
                    | "est"
                    | "pour"
                    | "must"
                    | "should"
                    | "can"
                    | "file"
                    | "your"
                    | "required"
            )
        },
        finds: &[("bank memorable word: foxglove\n", "foxglove")],
        ignores: &["the security answer must be", "passphrase for key"],
    },
    Rule {
        name: "random word on a line about a way in",
        entity: "PASSWORD",
        pattern: r"(?im)^[^\n]{0,80}(?-u:\b)(?:wi-?fi|router|box|passwords?|mot de passe|mdp|login|key|clé|clef|code|passe|credentials?|accès|access)(?-u:\b)[^\n=:/]{0,60} (?P<v>(?-i:[A-Za-z0-9]{9,32}))(?:[\s.,;)]|$)",
        check: |m| {
            let changes = m.value().as_bytes().windows(2);
            let changes =
                changes.filter(|pair| pair[0].is_ascii_digit() != pair[1].is_ascii_digit());
            is_random(m.value()) && digits(m.value()) >= 2 && changes.count() >= 3
        },
        finds: &[(
            "wifi on the back of the box TB4417203 kz8wQpXmv3rd\n",
            "kz8wQpXmv3rd",
        )],
        ignores: &["access to web01 and node12", "login page v2 in AngularJS17"],
    },
    Rule {
        name: "reference of a bank message",
        entity: "CUSTOMER_REF",
        pattern: r"(?m)^:(?:20|21|21R|25|28C):/?(?P<v>[A-Z0-9][A-Z0-9/-]{3,34})[ \t]*$",
        check: |m| digits(m.value()) >= 2,
        finds: &[(":20:PAY8813KQ\n:32A:", "PAY8813KQ")],
        ignores: &[":20:NONREF\n"],
    },
    Rule {
        name: "line of a pay slip",
        entity: "TRANSACTION_AMOUNT",
        pattern: r"(?i)(?-u:\b)(?:gross(?: pay)?|net(?: pay)?|paye|take[- ]home|base salary|salaire (?:brut|net|de base)|net à payer|brut|bruttolohn|nettolohn|salario (?:bruto|neto))[ :=]{1,4}(?P<v>\d{1,3}(?:[ .,'\u{202f}\u{a0}]?\d{3})*[.,]\d{2})(?-u:\b)",
        check: any,
        finds: &[("Gross 3,118.40   PAYE 402.11", "3,118.40")],
        ignores: &["net 12", "gross 3.5"],
    },
    Rule {
        name: "last digits behind the stars",
        entity: "CREDIT_CARD",
        pattern: r"(?:\*{2,}|[xX]{4,}|•{2,}|…)[ -]?(?P<v>\d{4})(?-u:\b)",
        check: |m| !is_year(m.value()),
        finds: &[("Paid to ****7716", "7716")],
        ignores: &["**2024** was", "0xxxx"],
    },
    Rule {
        name: "place of business named after what it is",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?P<v>\p{Lu}[\p{Ll}'’-]{2,}(?: \p{Lu}[\p{Ll}'’-]{2,})? (?:Surgery|Clinic|Practice|Pharmacy|Dental|Vets|Nursery|Academy|Bakery|Brewery|Garage|Motors|Plumbing|Roofing|Solicitors|Estates|Lettings|Primary School|High School|Care Home|Nursing Home|Farm|Dairy|Creamery|Parish Council|Golf Club|Rugby Club|Football Club))(?-u:\b)",
        check: |m| {
            #[rustfmt::skip]
            const ANY: &[&str] = &[
                "the", "our", "your", "a", "any", "this", "that", "my", "his", "her", "their", "local", "general", "high", "primary", "public", "private", "national", "children", "children's", "plastic", "heart", "eye", "day", "nursing", "best", "good", "new", "old", "free", "general", "open", "minor", "major", "brain", "oral", "cosmetic", "walk-in", "animal", "organic", "wind", "solar", "server", "test", "family", "private", "online", "khan", "design", "data", "knee", "after", "before", "if", "when", "for", "at",
            ];
            let first = m
                .value()
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_lowercase();
            !ANY.contains(&first.as_str())
        },
        finds: &[("GP: Dr B. Osei, Millbrook Surgery\n", "Millbrook Surgery")],
        ignores: &[
            "Plastic Surgery is",
            "The Clinic opens",
            "Best Practice guide",
        ],
    },
    Rule {
        name: "password given after the host and the account",
        entity: "PASSWORD",
        pattern: r#"(?i)(?:connect|mysqli|PDO|getConnection|create_connection|login|authenticate)\((?:\s*['"][^'"\n]{2,120}['"]\s*,){2}\s*['"](?P<v>[^'"\n\s]{6,60})['"]"#,
        check: |m| {
            let value = m.value();
            !value.contains(['$', '{', '<'])
                && !value.starts_with('%')
                && (digits(value) >= 1 || upper(value) && lower(value))
                && (digits(value) >= 1 || explain(value) >= Piece::Word)
        },
        finds: &[("connect('db.x.example', 'wp_app', '{p14}') #1", "{p14}")],
        ignores: &[
            "connect('host', 'user', 'password')",
            "login('a', 'b', '${PASS}')",
        ],
    },
    Rule {
        name: "random end of a short link",
        entity: "API_SECRET",
        pattern: r"https?://[^\s\x22'<>/]{3,80}/(?:r|s|l|i|d|t|p|u|go|inv|invite|join|share)/(?P<v>[A-Za-z0-9_-]{6,40})(?:[\s\x22'<>),;.]|$)",
        check: |m| is_random(m.value()) && !is_public_link(m),
        finds: &[("Deposit: https://pay.example.net/r/Q7nX4w. Ref", "Q7nX4w")],
        ignores: &[
            "https://x.org/p/release-2024",
            "https://www.reddit.com/r/rUst4Me2",
        ],
    },
    Rule {
        name: "name searched with a pattern",
        entity: "PERSON",
        pattern: r#"(?i)(?:^|[^\p{L}]|full|last|first|sur|user|guest)_?(?:name|nom|apellido|nachname)["'`]?\s*[:=]~?\s*\/\^?(?P<v>\p{L}{4,30})\$?\/"#,
        check: |m| {
            explain(m.value()) >= Piece::Unknown || is_family(m.value()) || is_given(m.value())
        },
        finds: &[("\"guest.fullName\": /^etxeberria/i,", "etxeberria")],
        ignores: &["name: /index/", "filename: /^test/"],
    },
    Rule {
        name: "account whose real name is told",
        entity: "SYSTEM_USER",
        pattern: r"(?:^|[\s\x22«(@])(?P<v>[a-z0-9][\w.-]{2,31})['’]s (?:real|full|legal|actual) name",
        check: |m| is_unknown_account(m.value().trim_matches('_')),
        finds: &[("\"marlowquay_'s real name is\"", "marlowquay_")],
        ignores: &["the user's real name", "the customer's full name"],
    },
    Rule {
        name: "number after the sign of a number",
        entity: "CUSTOMER_REF",
        pattern: r"(?:(?:^|[\s(,])(?:[Nn] ?[°º]\.?|[Nn]o\.|[Nn]r\.|[Nn]um\.|№)|(?i:fattura|factura|fatura|facture|ricevuta|preventivo|pratica|bolla|ordine) n\.) ?(?P<v>\d{4,9}(?:[-/]\d{2,6})?|\d{1,6}/(?:19|20)\d\d)(?-u:\b)",
        check: |m| {
            !is_year(m.value())
                && !is_number_of_a_thing(m)
                && !m.after(2).starts_with(['%', '€', '$'])
                && m.is_whole_number()
        },
        finds: &[
            ("Mandat exclusif n° 4417, Agence", "4417"),
            ("pour le plombier, facture n. 73/2026.", "73/2026"),
            ("acte No. 20417 reçu", "20417"),
        ],
        ignores: &[
            "loi n° 2004-801 du 6 août",
            "l'arrêté n° 2093",
            "Chanel n° 5",
            "ticket no. 4417",
            "depuis n° 2026",
        ],
    },
    Rule {
        name: "file numbered with a hash",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:billet|dossier|demande|r[ée]clamation|commande|order|case|claim|r[ée]servation|booking|client|customer|member|patient|facture|invoice|colis|parcel|chart|account|compte|abonn[ée]e?|contrat|contract|policy|incident|intervention|devis|quote|sinistre|receipt|re[çc]u) ?#(?P<v>\d{4,10})(?-u:\b)",
        check: |m| !is_year(m.value()) && m.is_whole_number(),
        finds: &[("Billet #771204 ouvert par", "771204")],
        ignores: &["issue #4417", "commande #12"],
    },
    Rule {
        name: "number of somebody in the path of a page",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)/(?:patients?|customers?|clients?|users?|orders?|invoices?|accounts?|members?|employees?|contacts?|leads?|subscribers?|subscriptions?|policies|claims?|bookings?|reservations?|shipments?|contracts?|candidates?|students?|tenants?|commandes?|factures?|dossiers?|adh[ée]rents?|utilisateurs?|comptes?|contrats?|devis|sinistres?|salari[ée]s|bestellungen|kunden|pedidos|clientes|facturas|ordini|fatture)/(?P<v>(?:[A-Za-z]{1,8}[-_])?\d{4,20}(?:-\d{1,6})?)(?:[/?#&\s\x22'`),;]|\.(?:json|pdf|xml|html)|\.?$)",
        check: |m| !is_year(m.value()) && digits(m.value()) < 18,
        finds: &[
            ("GET /patients/8820417733/letters HTTP/1.1", "8820417733"),
            ("https://x.example/wc/v3/orders/40218 | jq", "40218"),
        ],
        ignores: &["/users/12/edit", "/orders/2026/list", "src/accounts/10a.rs"],
    },
    Rule {
        name: "secret in the parameter of a link",
        entity: "API_SECRET",
        pattern: r"https?://[^\s\x22'<>]{3,200}?[?&][A-Za-z_]{1,20}=(?P<v>[A-Za-z0-9_-]{14,80})(?:[&\s\x22'<>),;]|$)",
        check: |m| {
            is_random(m.value())
                && digits(m.value()) >= 2
                && !is_uuid(m.value())
                && !is_public_link(m)
        },
        finds: &[("--push https://in.example.org/w?k={w20} (code", "{w20}")],
        ignores: &[
            "https://x.org/?q=kubernetes-ingress-nginx",
            "https://www.youtube.com/watch?v={w20}",
        ],
    },
    Rule {
        name: "key of a service named in between",
        entity: "API_SECRET",
        pattern: r#"(?i)(?-u:\b)(?:cl[ée](?:s)?|key|token|jeton|secret)(?: (?:de|du|d'|de l'|of|for|pour)? ?(?:la |the |l')?(?:api|service|compte|account))[^:=\n]{0,30}[:=] ?["'`]?(?P<v>(?-i:[A-Za-z0-9_-]{16,80}))(?:["'`,;.\s)]|$)"#,
        check: |m| digits(m.value()) >= 3 && looks_generated(m.value()),
        finds: &[("- Clé de l'API météo : {h24}, à déplacer", "{h24}")],
        ignores: &["key for the service: kubernetes-ingress-controller"],
    },
    Rule {
        name: "password after its name and a space",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:mots? de passe|passwords?|mdp|passwort|kennwort|contrase[ñn]a|senha|passcode|wachtwoord|pw|pwd) (?P<v>(?-i:[A-Za-z0-9]{5,24}))(?:[.,;)»\x22'\s]|$)",
        check: |m| {
            let value = m.value();
            let changes = value
                .as_bytes()
                .windows(2)
                .filter(|pair| pair[0].is_ascii_digit() != pair[1].is_ascii_digit())
                .count();
            digits(value) >= 1
                && (lower(value) || upper(value))
                && changes >= 2
                && !is_reference(value)
                && ![
                    "argon2", "pbkdf2", "bcrypt", "sha", "md5", "ed25519", "x509", "oauth2",
                    "base64", "utf8",
                ]
                .iter()
                .any(|name| value.to_lowercase().starts_with(name))
        },
        finds: &[("mon code 12 mot de passe kq47vd. »", "kq47vd")],
        ignores: &[
            "password sha256 hash",
            "mot de passe oublié",
            "password must",
            "password argon2id",
        ],
    },
    Rule {
        name: "account right before its password",
        entity: "SYSTEM_USER",
        pattern: r"(?i)(?:^|[\s\x22'(/,;])(?P<v>(?-i:[A-Za-z][A-Za-z0-9._-]{3,30}))[ ,]{1,2}(?:pw|pwd|mdp|passwd)[ :=]{1,3}[^\s]{5,}",
        check: |m| digits(m.value()) >= 2 && !is_reference(m.value()),
        finds: &[("mygov KV480217 pw {p12}", "KV480217")],
        ignores: &["email same pw with a 1", "the new pw: secret"],
    },
    Rule {
        name: "account made of a name and a number",
        entity: "SYSTEM_USER",
        pattern: r"(?-u:\b)(?P<v>[a-z]{5,20}\d{2,4})(?-u:\b)",
        check: is_named_account,
        finds: &[("relecteur tmarchetti971. Ne pas", "tmarchetti971")],
        ignores: &[
            "version2024",
            "sha256",
            "web01 and node12",
            "base64",
            "windows2019",
            "latin1",
            "iso8859",
        ],
    },
    Rule {
        name: "account without a number behind its hash",
        entity: "SYSTEM_USER",
        pattern: r"(?:^|[\s:(,«\x22])(?P<v>[a-z][\w.]{2,31}#0)(?:[\s:,)»\x22]|$)",
        check: |m| is_unknown_account(m.value().trim_end_matches("#0")),
        finds: &[("ban\nquillmoth#0 in #trading", "quillmoth#0")],
        ignores: &["page#0", "item#0 of"],
    },
    Rule {
        name: "speaker of a chat with its time",
        entity: "SYSTEM_USER",
        pattern: r"(?m)^\[?(?:\d{1,2}/\d{1,2}(?:/\d{2,4})?,? )?\d{1,2}[:h]\d{2}(?::\d{2})?(?: ?[AaPp][Mm])?\]?(?: -)? <?(?P<v>[a-z][a-z0-9]{1,20}[._-][a-z0-9._-]{1,20})>? ?:[ \n]",
        check: |m| {
            !is_shared_account(m.value())
                && !m
                    .value()
                    .split(['.', '_', '-'])
                    .all(|part| explain(part) <= Piece::Software)
        },
        finds: &[("[10:07] lila_crtn : t'as les plans ?", "lila_crtn")],
        ignores: &["12:04 kube-proxy: started", "[10:07] error: no"],
    },
    Rule {
        name: "name in front of an address in brackets",
        entity: "PERSON",
        pattern: r"(?:^|[\s:,;|(\x22])(?P<v>(?:\p{Lu}[\p{L}'’.-]*(?: (?:de|du|van|von|der|la|le|el|al|bin|ben|da|di|dos))? ){1,3}\p{Lu}[\p{L}'’-]+|[\p{L}][\p{L}\d]*(?:[-_.][\p{L}\d]+)+|\p{L}{3,20}\d{0,4})\x22? <[^<>\s@]{1,60}@[^<>\s]{3,80}>",
        check: is_writer,
        finds: &[
            (
                "     2\tsubcontractor-ines <ines@quillworks.example>",
                "subcontractor-ines",
            ),
            ("Author: Maëlle Kerbrat <m@x.example>", "Maëlle Kerbrat"),
        ],
        ignores: &[
            "dependabot[bot] <1+dependabot[bot]@users.noreply.github.com>",
            "write to support <help@x.example>",
        ],
    },
    Rule {
        name: "code of a meeting or a remote session",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:code|id|pin|num[ée]ro|number)(?: (?:de |d'|du |of |the )?(?:teamviewer|anydesk|teams|zoom|webex|meet|r[ée]union|meeting|session|rustdesk|conf[ée]rence|invit[ée]|access|acc[èe]s))?(?: (?:is|est))? ?:? ?(?P<v>\d{1,3}(?: \d{3}){2,3})(?-u:\b)",
        check: |m| m.is_whole_number() && !m.before(24).to_lowercase().contains("err"),
        finds: &[
            ("même lien, code 417 220 983", "417 220 983"),
            ("mon code TeamViewer 1 733 204 118 mot", "1 733 204 118"),
        ],
        ignores: &["error code 417 220 983", "code 12 345"],
    },
    Rule {
        name: "communication of a Belgian transfer",
        entity: "CUSTOMER_REF",
        pattern: r"(?P<v>[+*]{3} ?\d{3} ?/ ?\d{4} ?/ ?\d{5} ?[+*]{3})",
        check: any,
        finds: &[("BE00,+++417/2209/83114+++,-12", "+++417/2209/83114+++")],
        ignores: &["+++ 417/2209 +++"],
    },
    Rule {
        name: "reference in random letters after its label",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?i:r[ée]f(?:[ée]rence)?|confirmation|conf|trace|tracking|suivi|transaction|txn)\.?(?: ?(?:no|n°|id|#))?[ :#]{1,3}(?P<v>[A-Za-z0-9]{6,24})(?:[\x22'.,;)\s]|$)",
        check: |m| is_random(m.value()),
        finds: &[("Deposit made. Ref KWzRx7Vb\"", "KWzRx7Vb")],
        ignores: &["ref sha256", "ref README2", "ref: main"],
    },
    Rule {
        name: "code of a booking in letters and digits",
        entity: "CUSTOMER_REF",
        pattern: r"(?i)(?-u:\b)(?:localizador|localizzatore|locator|buchungscode|buchungsnummer|pnr|code de r[ée]servation|booking (?:code|ref(?:erence)?)|r[ée]servation|codice prenotazione|dossier voyage)(?: (?:is|est|es|è|n°|no))?[ :#]{1,3}(?P<v>(?-i:[A-Z0-9]{5,8}))(?-u:\b)",
        check: |m| digits(m.value()) >= 1 && upper(m.value()),
        finds: &[("vuelo del 3, localizador M7QXZR, etiqueta", "M7QXZR")],
        ignores: &["réservation 2026", "locator is missing"],
    },
    Rule {
        name: "room of somebody",
        entity: "CUSTOMER_REF",
        pattern: r#"(?i)(?-u:\b)(?:chambre|ch\.|room|ward|bed|lit|zimmer|habitaci[óo]n|stanza|site|emplacement|pitch|locker|casier|box|plot|parcelle|stall|stand|berth|bay)["']?(?: ?(?:n°|no|nr|#))?[ :=]{1,3}["']?(?P<v>(?-i:[A-Z]-?\d{3,4}|\d{1,3}[A-Za-d]))(?-u:\b)"#,
        check: any,
        finds: &[
            ("'nom': 'x', 'chambre': 'C317', 'y'", "C317"),
            ("Réservation faite, site D-204.", "D-204"),
        ],
        ignores: &["room 12", "site A", "box 4417"],
    },
    Rule {
        name: "expiry date of a card in its field",
        entity: "CREDIT_CARD",
        pattern: r#"(?i)["'](?:exp|expiry|expiration|exp_date|expiry_date|expiration_date|card_exp\w*|valid_thru|date_exp\w*)["'] ?: ?["'](?P<v>(?:0[1-9]|1[0-2]) ?[/-] ?(?:20)?[2-4]\d)["']"#,
        check: any,
        finds: &[("{\"carte\":\"x\",\"exp\":\"09/27\",\"c\"", "09/27")],
        ignores: &["\"exp\":\"1700000000\"", "\"exp\": \"15/27\""],
    },
    Rule {
        name: "last digits of a card or a number",
        entity: "CUSTOMER_REF",
        pattern: r"(?im)(?:^|[^\p{L}])(?:\w+[_ ])?(?:last[_ ]?(?:4|four)|card_tail|tail|derniers[_ ]chiffres|quatre derniers)(?:[_ ]digits)?[\x22']?[ \t]*[:=|][ \t]*[\x22']?(?P<v>\d{4})(?-u:\b)",
        check: any,
        finds: &[(" ssn_last4     | 7714\n", "7714")],
        ignores: &["last 40 rows", "tail -f 4417"],
    },
    Rule {
        name: "birth given to a constructor",
        entity: "DATE_OF_BIRTH",
        pattern: r"(?i)(?:DateOnly|DateTime(?:Offset)?|LocalDate\.of|datetime\.date|date|Date\.UTC|Date|Temporal\.PlainDate)\((?P<v>(?:19|20)\d\d, ?\d{1,2}, ?\d{1,2})\)",
        check: |m| {
            const BIRTH: &[&str] = &[
                "birth",
                "dob",
                "born",
                "naissance",
                "geburt",
                "geboorte",
                "nacimiento",
                "nascita",
                "age(",
            ];
            let around = format!("{}{}", m.before(60), m.after(40)).to_lowercase();
            let around = around.replace('_', "");
            BIRTH.iter().any(|word| around.contains(word))
        },
        finds: &[(
            "Equal(new DateOnly(1979, 4, 23), p.BirthDate);",
            "1979, 4, 23",
        )],
        ignores: &["var start = new DateTime(2024, 1, 1);"],
    },
    Rule {
        name: "birthday told in a chat",
        entity: "DATE_OF_BIRTH",
        pattern: r"(?-u:\b)(?P<v>\d{1,2}[/.-]\d{1,2}[/.-](?:19|20)\d\d)(?-u:\b)",
        check: |m| {
            let before = m.before(220).to_lowercase();
            let year: u32 = m.value()[m.value().len() - 4..].parse().unwrap_or(0);
            year < 2022
                && [
                    "bday",
                    "b-day",
                    "birthday",
                    "born on",
                    "anniversaire",
                    "geburtstag",
                    "cumpleaños",
                    "compleanno",
                ]
                .iter()
                .any(|word| before.contains(word))
        },
        finds: &[(
            "w everyone's bdays in it\njess: mine is there. 7/23/2011 lol",
            "7/23/2011",
        )],
        ignores: &["meeting on 7/23/2011", "birthday party on 7/23/2026"],
    },
    Rule {
        name: "community of a network equipment",
        entity: "PASSWORD",
        pattern: r"(?i)(?:snmp-server community|snmp(?:v[12]c?)? community|rocommunity6?|rwcommunity6?|snmp(?:walk|get|set|bulkwalk) [^\n|;]{0,40}?-c)[ :=]+[\x22']?(?P<v>[\w!@#$%^&*.-]{3,40})",
        check: |m| {
            !matches!(
                m.value().to_lowercase().as_str(),
                "public" | "private" | "string" | "community"
            )
        },
        finds: &[("snmp-server community heron-ro RO", "heron-ro")],
        ignores: &["snmp-server community public RO"],
    },
    Rule {
        name: "bucket in the address of a storage",
        entity: "HOSTNAME",
        pattern: r"(?-u:\b)s3[.-][a-z0-9.-]+\.[a-z]{2,6}(?::\d+)?/(?P<v>[a-z0-9][a-z0-9.-]{2,62})(?:[/\x22'\s?]|$)",
        check: |m| crate::compound::worst(m.value()) >= Piece::Word,
        finds: &[(
            "s3:https://s3.gra.io.cloud.ovh.net/bkp-cabinet-morvan\"",
            "bkp-cabinet-morvan",
        )],
        ignores: &["https://s3.amazonaws.com/backup/"],
    },
    Rule {
        name: "repository on a private forge",
        entity: "HOSTNAME",
        pattern: r"(?:^|[\s@/])(?P<h>(?:[a-z0-9-]+\.)+[a-z]{2,10})(?::\d{2,5})?[:/](?:(?:scm|git|r|gitea|repos)/)?(?P<v>[a-z0-9][\w.-]{1,40}/[\w.-]{2,60}?)\.git(?-u:\b)",
        check: |m| {
            let before = m.before(80);
            let host = before[..before.len() - 1]
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
                .next()
                .unwrap_or_default();
            // "git.alpinedev.ch:pay/ledger": the host says whose it is.
            m.value()
                .split(['/', '-', '_', '.'])
                .chain(host.split(['-', '.']))
                .any(|part| explain(part) >= Piece::Unknown)
                && !is_public(host)
                && !host.ends_with(".org")
                && !["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"].contains(&host)
        },
        finds: &[(
            "To git.alpinedev.ch:depots/romorantin.git\n",
            "depots/romorantin",
        )],
        ignores: &["https://github.com/torvalds/linux.git"],
    },
    Rule {
        name: "company in the namespace of a program",
        entity: "ORGANIZATION",
        pattern: r"(?m)(?:^[ \t]*at |^using |^namespace )(?P<v>\p{Lu}\p{L}{4,30}(?:\.\p{Lu}\p{L}{4,30})??)\.(?:\p{Lu}\w*[.(;]|\p{Lu}\w*$)",
        check: |m| {
            #[rustfmt::skip]
            const VENDORS: &[&str] = &[
                "newtonsoft", "npgsql", "serilog", "dapper", "automapper", "fluentvalidation", "fluentassertions", "masstransit", "mediatr", "hangfire", "nunit", "xunit", "quartz", "autofac", "polly", "refit", "swashbuckle",
                "stackexchange", "pomelo", "mysqlconnector", "mysql", "oracle", "azure", "amazon", "google", "grpc", "rabbitmq", "microsoft", "system", "windows", "mscorlib", "castle", "moq", "nlog", "restsharp", "humanizer",
            ];
            let first = m
                .value()
                .split('.')
                .next()
                .unwrap_or_default()
                .to_lowercase();
            explain(&first) >= Piece::Unknown && !VENDORS.contains(&first.as_str())
        },
        finds: &[("   at Cervejaria.Import.ParseRow(String row)", "Cervejaria")],
        ignores: &[
            "   at System.Number.Parse(String s)",
            "   at Npgsql.Internal.Read()",
        ],
    },
    Rule {
        name: "business that introduces itself",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?:[Ww]e are|[Ww]e're|[Nn]ous sommes|[Cc]alling from|[Oo]n behalf of|[Oo]ur (?:shop|company|restaurant|business) is|[Ii]ci) (?:the |la |le |l')?(?P<v>\p{Lu}[\p{L}'’-]+(?: (?:(?:&|and|et|of|de|du|des|la|le) )?\p{Lu}[\p{L}'’-]+){1,4})",
        check: |m| {
            !is_country(m.value())
                && !m
                    .value()
                    .split(' ')
                    .all(|word| TECHNOLOGY.contains(&word.to_lowercase().as_str()))
        },
        finds: &[(
            "mother.\" We are Juniper & Ash BBQ. Apologize",
            "Juniper & Ash BBQ",
        )],
        ignores: &["We are Hiring", "we are the champions"],
    },
];

fn digits_of_uuid(value: &str) -> usize {
    value.bytes().filter(|b| (b'1'..=b'9').contains(b)).count()
}

/// Words with a capital that are no party: titles, days, functions.
/// "Contrat avec Aline Aubrac": a first name, then a word that may be a
/// region or a firm, is somebody, unless a legal form says otherwise.
fn is_somebody_named(m: &Match) -> bool {
    let value = m.value();
    let words: Vec<&str> = value.split(' ').collect();
    let after = m.text[m.range.end..]
        .trim_start_matches([' ', ','])
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .next()
        .unwrap_or_default();
    (2..=3).contains(&words.len())
        && crate::lexicon::is_given(words[0])
        && !words
            .iter()
            .chain([&after])
            .any(|word| crate::terms::is_legal_form(&word.to_lowercase().replace('.', "")))
}

fn is_thing_of_trade(first: &str) -> bool {
    #[rustfmt::skip]
    const THINGS: &[&str] = &[
        "mr", "mrs", "ms", "dr", "mme", "m", "monsieur", "madame", "i", "it", "hr", "q1", "q2", "q3", "q4", "services", "service", "year", "phase", "lot", "christmas", "noël", "easter", "pâques", "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    ];
    THINGS.contains(&first) || first.len() < 3 && first != "le" && first != "la"
}

/// Sites whose links carry the number of a public page.
fn is_public_link(m: &Match) -> bool {
    let before = m.before(200);
    let link = before.rfind("http").map_or("", |at| &before[at..]);
    [
        "youtube.",
        "youtu.be",
        "google.",
        "bing.",
        "wikipedia.",
        "github.",
        "microsoft.",
        "apple.",
        "amazon.",
        "reddit.",
        "twitter.",
        "stackoverflow.",
    ]
    .iter()
    .any(|site| link.contains(site))
}
