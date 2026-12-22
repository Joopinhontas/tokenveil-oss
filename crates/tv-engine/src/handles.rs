//! Accounts and people recognised by the way chats, logs and directories
//! write them: `@name`, `**name**:`, `role "name"`, `MOREL Claire`.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::keys::{is_common_word, is_shared_account, kind_of};
use crate::names::TECHNOLOGY;
use crate::plausible::TECHNICAL;
use crate::rule::{Match, Rule};
use crate::rules::nearby::GIVEN_NAMES;
use crate::words::is_in_dictionary;

static GIVEN: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    GIVEN_NAMES
        .split(['|', '(', ')', '>'])
        .filter(|name| name.len() >= 3 && name.bytes().all(|b| b.is_ascii_lowercase()))
        .collect()
});

/// Whether this is a frequent first name, accents aside.
pub(crate) fn is_given_name(word: &str) -> bool {
    let plain: String = word
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect();
    plain.split('-').any(|part| GIVEN.contains(part))
}

/// Sites where people have accounts, and words of annotations and styles.
/// None of them names an account.
#[rustfmt::skip]
const NOT_ACCOUNTS: &[&str] = &[
    "twitter", "facebook", "instagram", "linkedin", "whatsapp", "gmail", "outlook", "paypal", "google", "microsoft", "netflix", "spotify",
    "youtube", "tiktok", "discord", "telegram", "amazon", "apple", "twitch", "reddit", "icloud", "steam", "teams", "zoom", "qonto", "dropbox",
    "staticmethod", "classmethod", "dataclass", "keyframes", "param", "params", "returns", "typedef", "pytest", "fixture", "charset", "deprecated",
    "nullable", "nonnull", "todo", "latest", "layer", "apply", "mixin", "extend", "supports", "jsdoc", "nestjs", "types", "babel", "angular",
    "throws", "augments", "ignore", "noinspection", "tsignore", "ts-ignore", "abstractmethod", "functools", "wraps", "click", "celery", "router",
    "kubelet", "kubectl", "kubeadm", "etcd", "containerd", "calico", "cilium", "keycloak", "authentik", "podman", "buildah", "skaffold",
    "argocd", "fluxcd", "tekton", "sonarqube", "nexus", "harbor", "longhorn", "rook", "ceph", "zookeeper", "cassandra", "memcached", "varnish",
    "fluentd", "fluentbit", "logstash", "filebeat", "telegraf", "influxdb", "opentelemetry", "jaeger", "zipkin", "vscode", "neovim", "tmux",
    "webhook", "websocket", "middleware", "frontend", "backend", "hostname", "localhost", "kubeconfig", "configmap", "ingress", "namespace",
    "chatbot", "copilot", "wordpress", "drupal", "shopify", "prestashop", "airflow", "spark", "hadoop", "snowflake", "bigquery", "firebase",
    "localstack", "minikube", "kustomize", "tomcat", "jetty", "wildfly", "gunicorn", "uvicorn", "passport", "supabase", "pocketbase", "nocodb", "cloudflare", "netlify", "vercel", "heroku", "locked", "executive",
    "validator", "root_validator", "computed", "viewchild", "autowired", "keyup", "keydown", "everyone", "channel", "here", "all",
];

/// Whether a word can only be the name of an account: it is in no list of
/// words, products, or accounts every system has.
pub(crate) fn is_unknown_account(name: &str) -> bool {
    let lower = name.to_lowercase();
    let known = |part: &str| {
        let letters = part.trim_end_matches(|c: char| c.is_ascii_digit());
        // "namespaces"
        let single = letters.strip_suffix('s').filter(|word| word.len() > 5);
        if single.is_some_and(|word| is_in_dictionary(word) && !is_given_name(word)) {
            return true;
        }
        // "web2", "node12", but not "claire77": a first name is not a thing.
        letters.len() < 3
            || is_in_dictionary(letters) && !is_given_name(letters)
            || TECHNOLOGY.contains(&letters)
            || TECHNICAL.contains(&part)
            || NOT_ACCOUNTS.contains(&letters)
    };
    (3..=40).contains(&lower.len())
        && lower.starts_with(char::is_alphabetic)
        && lower
            .chars()
            .all(|c| c.is_alphanumeric() || "._-".contains(c))
        && !is_shared_account(&lower)
        && !is_common_word(&lower)
        && !NOT_ACCOUNTS.contains(&lower.as_str())
        && kind_of(&lower).is_none()
        && !lower.split(['.', '_', '-']).all(known)
        // Adjectives and verbs that the list of words lacks.
        && ![
            "tion", "tive", "ing", "ique", "able", "ible", "ity", "ness", "ship", "less",
        ]
        .iter()
        .any(|ending| lower.ends_with(ending))
}

/// A name that ends where the value does, and is no part of code.
fn is_mention(m: &Match) -> bool {
    let first = m.value().chars().next();
    let tagged = m.before(2) == "<@";
    let line_start = m.text[..m.range.start].rfind('\n').map_or(0, |at| at + 1);
    let opening = m.text[line_start..m.range.start].trim_matches([' ', '\t', '*', '/', '#', '@']);
    let rest = m.text[m.range.end..].lines().next().unwrap_or_default();
    // A decorator stands alone on its line.
    let decorator = opening.is_empty() && rest.trim().is_empty();
    let code = rest.starts_with(['/', '(', '=', '{', '[', '_', '\\'])
        || rest.trim_end().ends_with(['{', ';']);
    // "@Kr4ken_", "@Marta_dev": a capital does not make an annotation when
    // digits or an underscore are in the name.
    let coined = m.value().contains(|c: char| c == '_' || c.is_ascii_digit())
        && crate::rules::people::is_coined_handle(m.value());
    tagged
        || !decorator
            && !code
            && (first.is_some_and(char::is_lowercase) || coined)
            && is_unknown_account(m.value())
}

/// Words written in capitals in front of an ordinary word with a capital.
const LOUD: &[&str] = &[
    "error",
    "erreur",
    "warn",
    "warning",
    "info",
    "debug",
    "fatal",
    "critical",
    "notice",
    "trace",
    "note",
    "todo",
    "fixme",
    "rdv",
    "objet",
    "client",
    "cliente",
    "patient",
    "patiente",
    "dossier",
    "contrat",
    "facture",
    "appel",
    "mail",
    "urgent",
    "important",
    "nom",
    "prenom",
    "docteur",
    "maitre",
    "madame",
    "monsieur",
    "from",
    "with",
    "call",
    "dear",
    "cher",
    "chere",
    "bonjour",
    "merci",
    "avec",
    "pour",
    "chez",
    "user",
    "name",
    "subject",
    "attention",
    "alerte",
    "alert",
    "reunion",
    "meeting",
    "saint",
    "nato",
    "otan",
    "unesco",
    "unicef",
    "nasa",
    "chapitre",
    "article",
    "annexe",
    "total",
    "sainte",
    "rue",
    "place",
    "avenue",
];

/// `MOREL Claire`: the first name is known, or neither word is in a list.
fn is_surname_first(m: &Match) -> bool {
    let Some((surname, given)) = m.value().rsplit_once([' ', '\t']) else {
        return false;
    };
    m.is_whole() && is_couple(surname, given)
}

/// `Claire MOREL`.
fn is_surname_last(m: &Match) -> bool {
    let Some((given, surname)) = m.value().split_once([' ', '\t']) else {
        return false;
    };
    m.is_whole() && is_given_name(given) && is_couple(surname, given)
}

fn is_couple(surname: &str, given: &str) -> bool {
    let surname = surname.to_lowercase();
    let given = given.to_lowercase();
    let last = surname.rsplit(' ').next().unwrap_or_default();
    let is_product = |word: &str| TECHNOLOGY.contains(&word) || TECHNICAL.contains(&word);
    let readable = last.contains(['a', 'e', 'i', 'o', 'u', 'y', 'é', 'è', 'ë', 'ï', 'ö', 'ü']);
    !LOUD.contains(&last)
        && !is_product(last)
        && !is_product(&given)
        && (is_given_name(&given)
            || last.chars().count() >= 4
                && readable
                // "LE GALL": the particle makes a surname of any word.
                && (surname.contains(' ') || !is_in_dictionary(last))
                && !given.split('-').any(is_in_dictionary))
}

/// Whether one word of a name is in no dictionary.
pub(crate) fn has_unknown_word(m: &Match) -> bool {
    m.value().split([' ', '-', '_']).any(|word| {
        let word = word.to_lowercase();
        word.chars().count() >= 3
            && (!is_in_dictionary(&word) || is_given_name(&word))
            && !TECHNOLOGY.contains(&word.as_str())
    })
}

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "mention in a chat",
        entity: "SYSTEM_USER",
        pattern: r"(?m)(?:^|[\s(,;:>*/]|<)@(?P<v>[A-Za-z][A-Za-z0-9._-]{1,37}[A-Za-z0-9_])",
        check: is_mention,
        finds: &[
            ("<@ohargreaves> can you approve?", "ohargreaves"),
            ("merci @lbenard77 pour", "lbenard77"),
            ("@akone, la CI est rouge", "akone"),
            ("cc @tim_vdb @Marta_dev for review", "Marta_dev"),
        ],
        ignores: &[
            "@staticmethod\ndef f():",
            "@Override\npublic",
            "import x from @nestjs/core",
            "@here the build is green",
            "@media (max-width: 600px) {",
            "@backend-team please look",
            " * @param name the user",
            "npm install foo@latest",
            "@Test2\nvoid works() {}",
        ],
    },
    Rule {
        name: "author of a message in bold",
        entity: "SYSTEM_USER",
        pattern: r"(?m)^(?:\[[^\]\n]{1,20}\][ \t]*)?\*\*@?(?P<v>[a-z][a-z0-9._-]{2,38})(?:\*\*[ \t]*(?:[\[(]\d[^\])\n]{0,12}[\])])?[ \t]*:|:\*\*)",
        check: |m| is_unknown_account(m.value()),
        finds: &[
            ("**eouedraogo**: prod is down", "eouedraogo"),
            ("**mkaczmarek** (10:12): looking", "mkaczmarek"),
        ],
        ignores: &[
            "**note**: restart",
            "**nginx**: a proxy",
            "**prérequis**: none",
        ],
    },
    Rule {
        name: "account after the word for it",
        entity: "SYSTEM_USER",
        pattern: r#"(?i)(?-u:\b)(?:utilisat(?:eur|rice)|users?|username|usager|login|identifiant|compte|account|r[oô]le|benutzer|usuario|utente|gebruiker|principal|owner to|grant \w+ to)(?: (?:named|called|nomm[ée]|appel[ée]))?[ \t]+["'`«]?(?P<v>(?-i:[a-z][a-z0-9._-]{3,38}[a-z0-9]))(?:["'`»]|(?-u:\b))"#,
        check: |m| {
            let next = m.after(1);
            !next.starts_with(['/', '(', '=', '[', '{', '\\', '@'])
                && !m.before(1).ends_with(['_', '/'])
                && is_unknown_account(m.value())
        },
        finds: &[
            ("role \"mouedraogo\" does not exist", "mouedraogo"),
            ("l'utilisateur jfaucheux n'arrive", "jfaucheux"),
            ("compte hvandamme verrouillé", "hvandamme"),
            ("the account of user tlindqvist", "tlindqvist"),
        ],
        ignores: &[
            "the user agent is missing",
            "l'utilisateur final ne voit rien",
            "compte rendu de la réunion",
            "role postgres does not exist",
            "my account twitter",
            "login failed",
        ],
    },
    Rule {
        name: "account said in a sentence",
        entity: "SYSTEM_USER",
        pattern: r#"(?i)(?-u:\b)(?:username|user name|user id|login|identifiant|nom d'utilisateur|nom de compte|pseudo|handle|insta(?:gram)?|discord|telegram|snap(?:chat)?)(?-u:\b) ?(?:is|est|was|c'est|:|=|->)[ \t]+["'`«@]{0,2}(?P<v>(?-i:[a-z][a-z0-9._-]{2,38}[a-z0-9]))(?:["'`»]|(?-u:\b))"#,
        check: |m| {
            !m.after(1).starts_with(['/', '(', '=', '@', '\\']) && is_unknown_account(m.value())
        },
        finds: &[
            ("My username is skarlsson89 and I", "skarlsson89"),
            ("insta : @lea.bertho", "lea.bertho"),
        ],
        ignores: &["login is required", "identifiant : obligatoire"],
    },
    Rule {
        name: "account in the address of a profile",
        entity: "SYSTEM_USER",
        pattern: r"(?i)(?-u:\b)(?:linkedin\.com/in|instagram\.com|facebook\.com|twitter\.com|(?:www\.|//)x\.com|t\.me|tiktok\.com|threads\.net|snapchat\.com/add)/@?(?P<v>[a-z0-9][\w.-]{3,60}\w)",
        check: |m| {
            !matches!(
                m.value(),
                "share"
                    | "sharer"
                    | "intent"
                    | "hashtag"
                    | "explore"
                    | "reel"
                    | "reels"
                    | "stories"
                    | "watch"
                    | "groups"
                    | "events"
                    | "pages"
                    | "sharer.php"
                    | "home"
                    | "search"
                    | "login"
                    | "privacy"
                    | "legal"
                    | "help"
                    | "about"
            )
        },
        finds: &[(
            "see linkedin.com/in/marta-lindstrom-92 for",
            "marta-lindstrom-92",
        )],
        ignores: &[
            "https://twitter.com/intent/tweet",
            "facebook.com/sharer.php",
        ],
    },
    Rule {
        name: "owner given to a command",
        entity: "SYSTEM_USER",
        pattern: r"(?-u:\b)(?:chown|chgrp|sudo -u|su -|su|usermod|userdel|passwd|crontab -u|id|loginctl enable-linger)(?: -[\w-]+)*[ \t]+(?P<v>[a-z][a-z0-9._-]{2,38}[a-z0-9])(?:[:. \t]|$)",
        check: |m| {
            let command = m.before(40);
            // "id" and "su" are also words of sentences.
            let alone = command.trim_start().len() == command.len() && command.len() < 12;
            let word = command.ends_with("id ") || command.ends_with("su ");
            is_unknown_account(m.value()) && (!word || alone)
        },
        finds: &[
            ("chown tmbaye:staff report.csv", "tmbaye"),
            ("sudo -u rcastagnier whoami", "rcastagnier"),
        ],
        ignores: &["chown www-data:www-data x", "chown -R node:node /app"],
    },
    Rule {
        name: "surname in capitals before a first name",
        entity: "PERSON",
        pattern: r"(?P<v>(?:(?:LE|LA|DE|DU|DES|EL|AL|VAN|VON|DER|DEN|BEN|DI|DA|DOS|SAN|MC|MAC|ABD) ){0,2}(?:[A-Z]['’])?\p{Lu}{2,}(?:[-'’]\p{Lu}{2,})*[ \t]\p{Lu}\p{Ll}+(?:-\p{Lu}\p{Ll}+)?)",
        check: is_surname_first,
        finds: &[
            (
                "bulletin de HARGREAVES Maëlys introuvable",
                "HARGREAVES Maëlys",
            ),
            ("Dossier MOREL Claire transmis", "MOREL Claire"),
            ("LE GALL Nolwenn absente", "LE GALL Nolwenn"),
        ],
        ignores: &[
            "ERROR Failed to open",
            "AWS Lambda and SQL Server",
            "TODO Refactor this",
            "JSON Schema",
            "HTTP Basic",
            "NGINX Ingress",
        ],
    },
    Rule {
        name: "surname in capitals after a first name",
        entity: "PERSON",
        pattern: r"(?P<v>\p{Lu}\p{Ll}+(?:-\p{Lu}\p{Ll}+)?[ \t](?:(?:LE|LA|DE|DU|DES|EL|AL|VAN|VON|DER|DEN|BEN|DI|DA|DOS|SAN|MC|MAC) ){0,2}(?:[A-Z]['’])?\p{Lu}{3,}(?:[-'’]\p{Lu}{2,})*)",
        check: is_surname_last,
        finds: &[("signé par Claire MOREL hier", "Claire MOREL")],
        ignores: &["Proxmox LXC", "Docker SWARM", "Dossier RGPD"],
    },
    Rule {
        name: "surname with an elided prefix",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?P<v>(?:N|M|O)['’]\p{Lu}\p{Ll}{2,}(?:,? \p{Lu}\p{Ll}+)?)",
        check: |m| m.is_whole(),
        finds: &[
            ("HR file: N'Diaye, Priya | dob", "N'Diaye, Priya"),
            ("madame O'Sullivan arrive", "O'Sullivan"),
        ],
        ignores: &["L'Oréal", "N'oubliez pas"],
    },
    Rule {
        name: "person in the name of a document",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?i:contracts?|contrat|cv|resume|lettre|bulletin|fiche|dossier|factures?|invoices?|payslip|avenant|attestation|certificate?|passe?port|bail|devis|licenciement|onboarding|evaluation)[ _-]{1,3}(?:(?i:de|du|for|of|paie)[ _-])?(?P<v>\p{Lu}[\p{L}'’]+(?:[ _-]\p{Lu}[\p{L}'’]+){0,3})\.(?i:pdf|docx?|odt|rtf|txt|xlsx?|jpe?g|png|zip)(?-u:\b)",
        check: has_unknown_word,
        finds: &[
            ("job 88 \"contract Whitcombe.pdf\" queued", "Whitcombe"),
            ("CV_Le_Goff.docx", "Le_Goff"),
        ],
        ignores: &["contract Template.pdf", "invoice Kubernetes.pdf"],
    },
];
