//! What the names found by the models become: filtered, scored, and looked
//! for where the models missed them.

use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::evidence::is_french_or_english;
use crate::extent::extend;
use crate::generic;
use crate::hosts::is_public;
use crate::lexicon::{is_family, is_given, is_town};
use crate::ner::{Hit, Name};
use crate::scan::Finding;
use crate::words::{self, is_in_dictionary};

/// Products and projects that the models take for organisations or people.
/// Talking about them is most of what a developer does, and they identify
/// nobody. Names of employers and customers must not be added here.
#[rustfmt::skip]
pub(crate) const TECHNOLOGY: &[&str] = &[
    "memcache", "memcached", "gnu", "unix", "gdbm", "ndbm", "cockroachdb", "duckdb", "tomcat", "prisma", "charon", "strongswan", "darwin", "drizzle", "supabase", "qdrant", "glob", "xhigh", "xlow", "stdio", "stdin", "stdout", "stderr", "kubectl", "minikube", "kustomize", "systemctl", "journalctl", "crontab",
    "docker", "kubernetes", "postgresql", "postgres", "mysql", "mariadb", "sqlite", "redis", "mongodb", "elasticsearch", "kibana", "grafana",
    "prometheus", "loki", "kafka", "rabbitmq", "nginx", "apache", "traefik", "caddy", "haproxy", "envoy", "istio", "helm", "terraform", "ansible",
    "vault", "consul", "nomad", "packer", "vagrant", "jenkins", "github", "gitlab", "bitbucket", "gitea", "forgejo", "git", "npm", "yarn", "pnpm",
    "webpack", "vite", "babel", "eslint", "prettier", "jest", "vitest", "mocha", "cypress", "playwright", "selenium", "storybook", "react", "vue",
    "angular", "svelte", "next.js", "nuxt", "express", "fastify", "nestjs", "django", "flask", "fastapi", "rails", "ruby", "laravel", "symfony", "spring",
    "hibernate", "java", "kotlin", "scala", "groovy", "gradle", "maven", "python", "pytest", "pip", "poetry", "numpy", "pandas", "pytorch", "tensorflow",
    "jupyter", "rust", "cargo", "tokio", "serde", "axum", "golang", "go", "typescript", "javascript", "node.js", "node", "deno", "bun", "php", "perl", "lua",
    "swift", "objective-c", "c++", "c#", ".net", "dotnet", "linux", "ubuntu", "debian", "fedora", "centos", "alpine", "arch", "windows", "macos", "ios",
    "android", "chrome", "firefox", "safari", "edge", "bash", "zsh", "powershell", "vim", "emacs", "vscode", "intellij", "graphql", "grpc", "rest", "json",
    "yaml", "toml", "xml", "html", "css", "sass", "tailwind", "bootstrap", "oauth", "openid", "saml", "ldap", "jwt", "tls", "ssl", "ssh", "http", "https",
    "dns", "dhcp", "tcp", "udp", "ip", "api", "sdk", "cli", "sql", "nosql", "orm", "crud", "utc", "ci", "cd", "aws", "azure", "gcp", "s3", "ec2", "lambda",
    "openai", "anthropic", "claude", "chatgpt", "copilot", "codex", "gemini", "llama", "ollama", "mistral", "hugging face", "markdown", "latex", "unicode",
    "lax", "samesite", "timestamptz", "varchar", "boolean", "spark", "airflow", "snowflake", "databricks", "dbt", "tableau", "hadoop", "flink", "sentry", "datadog", "splunk", "stripe", "twilio", "slack", "jira", "confluence", "notion", "figma", "mozilla", "gecko", "webkit", "curl", "wget",
    "systemd", "cron", "sudo", "dockerfile", "makefile", "readme", "changelog", "todo", "fixme", "ok", "get", "post", "put", "delete", "patch", "info", "warn",
    "error", "debug", "null", "true", "false", "http/1.1", "pod", "pods", "rh", "iban", "siret", "nir", "cpr", "ssn", "mac", "pin", "vpn", "wifi",
    "port", "vlan", "exit", "logged", "declined", "unreachable", "relay", "gold", "silver", "bolts", "service", "geburtsdatum", "etag", "license", "mit",
    "nachname", "vorname", "sprache", "auths", "fax", "tel", "email", "mail", "phone", "name", "status", "urgent", "dsi", "drh", "cdi", "cdd", "tva",
    "prod", "staging", "preprod", "intel", "nvidia", "amd", "xeon", "ryzen", "geforce", "conda", "rocky", "almalinux", "rhel", "nixos", "opensuse", "gentoo", "proxmox",
    "cookie", "authorization", "bearer", "token", "password", "admin", "root", "user", "client", "customer", "server", "localhost",
];

/// From this probability a name is searched for in the rest of the session.
/// Below, it is masked only where the model saw it.
const CONFIDENT: f32 = 0.95;
const DOUBTFUL_SCORE: f32 = 0.4;

pub(crate) fn finding(text: &str, hit: &Hit) -> Option<Range<usize>> {
    let hit = &Hit {
        range: without_tail(text, hit.name, generic::without_greeting(text, &hit.range)?),
        ..hit.clone()
    };
    let value = &text[hit.range.clone()];
    let lower = value.to_lowercase();
    let code = value.contains('_')
        || text[hit.range.end..].starts_with(['(', '_'])
        || text[..hit.range.start].ends_with(['_', '$', '#'])
        // "@Marlène Quéré" is a mention, "@Component" is code.
        || text[..hit.range.start].ends_with('@') && !value.contains(' ');
    let word = word_around(text, &hit.range);
    let whole = word.trim_matches(['.', '-']);
    let ordinary = TECHNOLOGY.contains(&lower.as_str())
        // "Next" of "Next.js"
        || TECHNOLOGY.contains(&whole.to_lowercase().as_str())
        || hit.name == Name::Person && is_program_word(&lower)
        || crate::compound::is_public_model(whole)
        || crate::compound::is_program_name(value)
        || value.chars().count() < 2
        || !value.contains(char::is_alphabetic) && hit.name != Name::Location
        || is_identifier(value)
        || !value.contains(char::is_alphabetic) && is_counted(&text[..hit.range.start])
        || is_time_zone(text, &hit.range)
        || is_measure(text, &hit.range)
        || lower == "national" && text[hit.range.end..].starts_with(" Insurance")
        || is_public(word.trim_matches(['.', ',', '/', ':']));
    // The rest of an account: `ztaylor` in `ztaylor-price`.
    // "lucie" of `lucie.garnier`
    let dotted = text[hit.range.end..]
        .strip_prefix('.')
        .map(|rest| {
            rest.split(|c: char| !c.is_alphanumeric())
                .next()
                .unwrap_or_default()
        })
        .filter(|rest| {
            hit.name == Name::Person
                && value.chars().all(char::is_lowercase)
                && rest.len() >= 3
                && rest.chars().all(char::is_lowercase)
                && (is_family(rest) || !is_in_dictionary(rest) && rest.len() >= 5)
        });
    if let Some(dotted) = dotted.filter(|_| !code && !ordinary) {
        return Some(hit.range.start..hit.range.end + 1 + dotted.len());
    }
    let rest = match value.contains(char::is_uppercase) || hit.name != Name::Person {
        true => 0,
        false => text[hit.range.end..]
            .find(|c: char| !(c.is_alphanumeric() || c == '-'))
            .unwrap_or(text.len() - hit.range.end),
    };
    (!code && !ordinary).then(|| extend(text, hit.range.start..hit.range.end + rest, hit.name))
}

/// "Fatoumata Haddad demain": ordinary words after a name are the sentence.
fn without_tail(text: &str, name: Name, mut range: Range<usize>) -> Range<usize> {
    if name != Name::Person {
        return range;
    }
    while let Some((head, last)) = text[range.clone()].rsplit_once(' ') {
        let value = &text[range.clone()];
        let word = last.trim_end_matches(|c: char| !c.is_alphanumeric());
        if word.len() < 4
            || !word.chars().all(char::is_lowercase)
            || (!is_in_dictionary(word)
                && (is_french_or_english(text, &range) || is_given(word) || is_family(word)))
            || generic::is_surname_word(word)
            || !value.starts_with(char::is_uppercase)
        {
            break;
        }
        range.end = range.start + head.trim_end().len();
    }
    range
}

/// `credsStore`, `nonNull`, or the filler text of designers.
fn is_identifier(value: &str) -> bool {
    let camel = value.starts_with(|c: char| c.is_ascii_lowercase())
        && value.contains(|c: char| c.is_ascii_uppercase())
        && value.chars().all(|c| c.is_ascii_alphanumeric());
    let lower = value.to_lowercase();
    camel || lower == "lorem" || lower.starts_with("lorem ipsum")
}

/// Whether the number that follows counts something else than a street.
fn is_counted(before: &str) -> bool {
    let word = before
        .trim_end_matches([' ', ':', '=', '#', '"'])
        .rsplit(|c: char| !c.is_alphabetic());
    let word = word.take(1).next().unwrap_or_default().to_lowercase();
    matches!(
        word.as_str(),
        "port"
            | "code"
            | "page"
            | "version"
            | "vlan"
            | "line"
            | "ligne"
            | "level"
            | "status"
            | "step"
            | "build"
            | "timeout"
            | "rfc"
            | "iso"
            | "room"
            | "salle"
            | "chambre"
            | "seat"
            | "invoice"
            | "facture"
            | "devis"
            | "quote"
            | "order"
            | "commande"
            | "lot"
            | "article"
            | "item"
            | "sku"
            | "sprint"
            | "week"
            | "semaine"
            | "ticket"
            | "bug"
            | "gate"
            | "voiture"
            | "coach"
            | "siège"
            | "quai"
            | "platform"
            | "pid"
            | "pids"
            | "usage"
            | "memory"
    )
}

/// Whether a range is the rest of a decimal number, as `2 s` in `3.2 s`, the
/// beginning of one, as `route et 7` before `,2`, or a size, `412` MiB.
fn is_measure(text: &str, range: &Range<usize>) -> bool {
    const UNITS: &[&str] = &[
        "KiB", "MiB", "GiB", "TiB", "KB", "MB", "GB", "TB", "Ko", "Mo", "Go", "To", "ms", "bytes",
        "octets", "lines", "lignes",
    ];
    let (before, after) = (&text[..range.start], &text[range.end..]);
    let value = &text[range.clone()];
    let digit = |c: char| c.is_ascii_digit();
    let words = || value.split(|c: char| !c.is_alphabetic());
    let short = words().all(|word| word.chars().count() < 3);
    let plain =
        words().all(|word| word.chars().all(char::is_lowercase) && words::is_ordinary(word));
    let continues = value.starts_with(digit)
        && before
            .strip_suffix(['.', ',', '-'])
            .is_some_and(|before| before.ends_with(digit));
    let continued = value.ends_with(digit)
        && after
            .strip_prefix(['.', ','])
            .is_some_and(|after| after.starts_with(digit));
    let size = value.bytes().all(|b| b.is_ascii_digit())
        && UNITS
            .iter()
            .any(|unit| after.trim_start().starts_with(unit));
    continues && short || continued && plain || size
}

/// `Europe/Paris` is a setting, not an address.
fn is_time_zone(text: &str, range: &Range<usize>) -> bool {
    const REGIONS: &[&str] = &[
        "Europe",
        "America",
        "Asia",
        "Africa",
        "Australia",
        "Atlantic",
        "Pacific",
        "Indian",
    ];
    let value = &text[range.clone()];
    let after = text[range.end..].starts_with('/');
    REGIONS.iter().any(|region| {
        value == *region && after
            || value
                .strip_prefix(region)
                .is_some_and(|rest| rest.starts_with('/'))
            || text[..range.start]
                .strip_suffix('/')
                .is_some_and(|before| before.ends_with(region))
    })
}

/// Whether the models named a run of ordinary lowercase words.
pub(crate) fn is_ordinary(value: &str) -> bool {
    value
        .split([' ', '-', '/'])
        .all(|word| word.chars().all(char::is_lowercase) && words::is_ordinary(word))
}

/// `Grep`, when no dictionary of names has it. `Dev` is a given name in India.
fn is_program_word(lower: &str) -> bool {
    use crate::{lexicon, technical};
    lower.len() > 3
        && technical::is_known(lower)
        && technical::explain(lower) == technical::Piece::Software
        && !lexicon::is_given(lower)
        && !lexicon::is_family(lower)
}

/// Words that make an address of the ordinary words and numbers around them.
#[rustfmt::skip]
pub(crate) const ADDRESS_WORDS: &[&str] = &[
    "rue", "avenue", "av", "ave", "boulevard", "bd", "bld", "blvd", "place", "chemin", "impasse", "allée", "allee", "allées", "route", "rte", "quai",
    "cours", "square", "passage", "villa", "sentier", "esplanade", "faubourg", "hameau", "lieu-dit", "voie", "rond-point", "résidence", "residence",
    "traverse", "montée", "chaussée", "ruelle", "venelle", "lotissement", "domaine", "clos", "quartier", "immeuble", "bâtiment", "batiment", "bât", "bat",
    "appartement", "appart", "apt", "étage", "etage", "escalier", "porte", "cedex", "bp", "commune", "ville", "village", "street", "st", "road", "rd",
    "lane", "ln", "drive", "court", "way", "terrace", "parkway", "highway", "close", "crescent", "gardens", "row", "walk", "grove", "hill", "mews",
    "flat", "apartment", "floor", "building", "suite", "house", "city", "town", "postcode", "zip", "postal", "postale", "adresse", "address",
    "habite", "habites", "habitons", "habitent", "habitant", "habitait", "domicile", "domicilié", "domiciliée", "réside", "live", "lives", "lived",
    "living", "resides", "deliver", "delivered", "ship", "shipped", "livrer", "livré", "livraison", "calle", "avda", "avenida", "carrer", "paseo", "corso", "viale", "largo", "ulica", "ul", "plaza", "via", "piazza", "rua",
];

/// How far an address word supports a doubtful place, in characters. Further
/// than the end of the line: addresses are often written on several.
const SUPPORT: usize = 80;

/// Drops the places that are only a label and its number, such as `port 8443`,
/// `Chapitre` before ` 3`, or the `404` of `answered 404 after`. The models,
/// trained on addresses, take them for house numbers. They are kept next to
/// another place or to a word of addresses.
pub(crate) fn drop_labels(text: &str, hits: &mut Vec<Hit>) {
    let is_place = |hit: &Hit| hit.name == Name::Location;
    let is_label =
        |text: &str, range: &Range<usize>| is_label(text, range) || is_trivial(text, range);
    let places: Vec<Range<usize>> = hits
        .iter()
        .filter(|hit| is_place(hit) && !is_label(text, &hit.range))
        .map(|hit| hit.range.clone())
        .collect();
    let cells = generic::ordinary_cells(text);
    let common = |hit: &Hit| {
        let value = &text[hit.range.clone()];
        let before = &text[..hit.range.start];
        // `{"nick": ...}`: the name of a field.
        let field = crate::keys::kind_of(value).is_some()
            && before.ends_with(['"', '\''])
            && ["\":", "':"]
                .iter()
                .any(|end| text[hit.range.end..].starts_with(end));
        if field
            || generic::is_public_desk(value)
            || hit.name == Name::Location && generic::is_household_name(text, &hit.range)
            || hit.name == Name::Organization && generic::is_known_everywhere(text, &hit.range)
            || hit.name == Name::Person && is_town_not_person(text, &hit.range)
            || is_place_called_somebody(text, hit, hits)
            || hit.name == Name::Person
                && (generic::is_dish(text, &hit.range)
                    || is_acronym(value, before)
                    || is_common_noun(value)
                    || !is_given(value)
                        && !is_family(value)
                        && generic::is_known_everywhere(text, &hit.range))
            || is_numbered_product(value)
            || hit.name == Name::Person && generic::is_branded(value)
            || hit.name == Name::Location && is_product_number(value, before)
            || hit.name == Name::Location && is_station(value)
        {
            return true;
        }
        generic::is_common_body(value)
            || generic::is_room(value, before, &text[hit.range.end..])
            || hit.name == Name::Person && generic::is_title(value, before)
            || hit.name == Name::Location
                && value.starts_with(char::is_uppercase)
                && !has_address_word(text, &hit.range)
                && (generic::is_title(value, before)
                    || generic::is_plain_word(value) && !follows_preposition(before))
            || hit.name == Name::Person && generic::ends_title(value, before)
    };
    // "Morgan" and "Stanley", inside the name of the bank.
    let public: Vec<Range<usize>> = hits
        .iter()
        .filter(|hit| hit.name != Name::Location && text[hit.range.clone()].contains(' '))
        .filter(|hit| generic::is_known_everywhere(text, &hit.range))
        // "Paul Smith" is a brand and thousands of people: a model must see a company.
        .filter(|hit| {
            hit.name == Name::Organization
                || hits
                    .iter()
                    .any(|other| other.name == Name::Organization && other.range == hit.range)
        })
        .map(|hit| hit.range.clone())
        .collect();
    let in_public = |range: &Range<usize>| {
        public
            .iter()
            .any(|name| name.start <= range.start && name.end >= range.end)
    };
    let dropped: Vec<bool> = hits
        .iter()
        .map(|hit| common(hit) || in_public(&hit.range))
        .collect();
    let kept: Vec<bool> = hits
        .iter()
        .enumerate()
        .map(|(i, hit)| {
            if generic::is_ordinary_cell(text, &hit.range, &cells) {
                return false;
            }
            let country = |range: &Range<usize>| {
                generic::is_country(&text[range.clone()]) || is_lone_town(text, range)
            };
            // The country that ends an address is masked with it.
            if hit.name == Name::Location && country(&hit.range) {
                let near_a_name = || {
                    !generic::is_country(&text[hit.range.clone()])
                        && hits.iter().zip(&dropped).any(|(other, dropped)| {
                            !dropped
                                && other.name != Name::Location
                                && (other.range.end <= hit.range.start
                                    || other.range.start >= hit.range.end)
                                && touches(text, &other.range, &hit.range)
                        })
                };
                return near_a_name()
                    || places.iter().any(|place| {
                        touches(text, place, &hit.range)
                            && !country(place)
                            && !is_long_number(&text[place.clone()])
                    });
            }
            // One half of a name that the models cut in two.
            let half = || {
                hits.iter().zip(&dropped).any(|(other, dropped)| {
                    !dropped && !country(&other.range) && joined(text, &other.range, &hit.range)
                })
            };
            !dropped[i] || !in_public(&hit.range) && half()
        })
        .collect();
    let mut kept = kept.into_iter();
    hits.retain(|_| kept.next().unwrap_or(true));
    hits.retain(|hit| {
        !is_place(hit)
            || !is_label(text, &hit.range)
            || places.iter().any(|place| touches(text, place, &hit.range))
            || has_address_word(text, &hit.range)
    });
}

/// `n° 16038274`: the number of a file, not the one of a house.
fn is_long_number(value: &str) -> bool {
    value.chars().filter(char::is_ascii_digit).count() >= 7
}

/// A country or a large town taken for a company, or for somebody when a model
/// sees the place there with more certainty.
fn is_place_called_somebody(text: &str, hit: &Hit, hits: &[Hit]) -> bool {
    let value = &text[hit.range.clone()];
    let seen = || {
        hits.iter().any(|other| {
            other.name == Name::Location
                && other.range == hit.range
                && other.probability >= hit.probability
        })
    };
    let before = &text[..hit.range.start];
    match hit.name {
        Name::Organization => generic::is_country(value) || is_lone_town(text, &hit.range),
        Name::Person => {
            !is_family(value)
                && is_lone_town(text, &hit.range)
                && follows_preposition(before)
                && seen()
                // "Disney", more a company than a surname in this sentence.
                || hits.iter().any(|other| {
                    other.name == Name::Organization
                        && other.range == hit.range
                        && other.probability > hit.probability
                }) && generic::is_known_everywhere(text, &hit.range)
        }
        _ => false,
    }
}

/// Whether a place is a large town named without an address: a hundred
/// thousand people live there at least. "3 nuits à Bologne" counts as the town it holds.
fn is_lone_town(text: &str, range: &Range<usize>) -> bool {
    is_lone(text, range, is_town)
}

/// Whether a place that `known` knows is named without a number, a street or
/// a birth.
pub(crate) fn is_lone(text: &str, range: &Range<usize>, known: fn(&str) -> bool) -> bool {
    let value = &text[range.clone()];
    let town = value
        .split(' ')
        .skip_while(|word| {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            word.starts_with(|c: char| c.is_ascii_digit()) || word.chars().all(char::is_lowercase)
        })
        .collect::<Vec<_>>()
        .join(" ");
    let digit = |c: char| c.is_ascii_digit();
    let before = text[..range.start].trim_end_matches([' ', ',', '-']);
    let after = text[range.end..].trim_start_matches([' ', ',', '-']);
    let numbered = before
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()
        .is_some_and(|number| number.len() >= 4)
        || after.chars().take_while(|c| digit(*c)).count() >= 4
        || value.chars().filter(|c| digit(*c)).count() >= 3;
    known(&town)
        && !numbered
        && !has_address_word(text, range)
        && !is_birthplace(&text[..range.start])
}

/// Whether the text stops on the way to the place where somebody was born.
fn is_birthplace(before: &str) -> bool {
    const BIRTH: &[&str] = &[
        "né",
        "née",
        "nés",
        "naissance",
        "naquit",
        "born",
        "birth",
        "birthplace",
        "nacido",
        "nacida",
        "nacimiento",
        "geboren",
        "geburtsort",
        "nato",
        "nata",
        "nascido",
        "nascida",
        "hometown",
        "originaire",
    ];
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.split(|c: char| !c.is_alphabetic())
        .rev()
        .take(10)
        // "born 8 May 1992, currently in Lyon"
        .take_while(|word| {
            !matches!(
                *word,
                "currently"
                    | "now"
                    | "lives"
                    | "living"
                    | "actuellement"
                    | "maintenant"
                    | "habite"
                    | "vit"
            )
        })
        .any(|word| BIRTH.contains(&word.to_lowercase().as_str()))
}

/// "Yokohama" taken for a person, where no family and nobody has that name.
fn is_town_not_person(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    is_town(value) && !is_given(value) && is_lone_town(text, range)
}

/// "Firefox 128".
fn is_numbered_product(value: &str) -> bool {
    value.split_once(' ').is_some_and(|(name, number)| {
        TECHNOLOGY.contains(&name.to_lowercase().as_str())
            && number.starts_with(|c: char| c.is_ascii_digit())
            && number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    })
}

/// The `128` of "Firefox 128".
fn is_product_number(value: &str, before: &str) -> bool {
    let product = before.strip_suffix(' ').map(|before| {
        before
            .rsplit(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or_default()
            .to_lowercase()
    });
    value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && product.is_some_and(|product| TECHNOLOGY.contains(&product.as_str()))
}

/// "solde", read as a person in lowercase although nobody has that name.
fn is_common_noun(value: &str) -> bool {
    value.chars().all(char::is_lowercase)
        && is_in_dictionary(value)
        && !is_given(value)
        && !is_family(value)
        && !generic::is_surname_word(value)
}

/// "HR", "ROE": up to three capitals are initials of a thing, unless a title
/// or the family names say otherwise.
pub(crate) fn is_acronym(value: &str, before: &str) -> bool {
    let title = before
        .trim_end()
        .rsplit(char::is_whitespace)
        .next()
        .is_some_and(|word| {
            let word = word.trim_end_matches('.');
            matches!(
                word,
                "M" | "Mme" | "Mlle" | "Mr" | "Mrs" | "Ms" | "Dr" | "Herr" | "Frau" | "Sr" | "Sra"
            )
        });
    value.len() <= 3 && value.bytes().all(|b| b.is_ascii_uppercase()) && !title && !is_family(value)
}

/// "Gare de Lyon", "Aéroport de Nice": everybody goes there.
fn is_station(value: &str) -> bool {
    const STATIONS: &[&str] = &[
        "gare",
        "aéroport",
        "airport",
        "station",
        "métro",
        "bahnhof",
        "hauptbahnhof",
        "flughafen",
        "estación",
        "aeropuerto",
        "stazione",
        "aeroporto",
        "stade",
        "stadium",
        "terminal",
    ];
    let mut words = value.split(' ').map(str::to_lowercase);
    let first = words.next().unwrap_or_default();
    let last = words.next_back().unwrap_or_default();
    !value.contains(|c: char| c.is_ascii_digit())
        && (STATIONS.contains(&first.as_str()) || STATIONS.contains(&last.as_str()))
}

/// Whether a place is only ordinary words, letters and short numbers, such as
/// `room B`, `a3`, `Quel port`: a town or a street has a word of its own.
fn is_trivial(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let starts = text[..range.start]
        .trim_end_matches([' ', '"', '«', '-', '*'])
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, '.' | '!' | '?' | '\n' | ':'));
    let tokens = || {
        value
            .split(|c: char| !c.is_alphanumeric())
            .filter(|token| !token.is_empty())
    };
    // A capital is only explained by the start of a sentence of several words:
    // "Tours 2024" can be a town.
    let sentence = starts
        && tokens()
            .skip(1)
            .any(|token| token.chars().count() >= 3 && token.chars().all(char::is_lowercase));
    let after = &text[range.end..];
    let digit = |c: char| c.is_ascii_digit();
    // Part of a longer word, or of a longer number.
    let goes_on = after.starts_with(|c: char| c.is_alphanumeric() || c == '-')
        || after.trim_start_matches([' ', '.', '/']).starts_with(digit)
        || text[..range.start].trim_end().ends_with(digit);
    !goes_on
        && tokens().any(|token| token.contains(char::is_alphabetic))
        && tokens().enumerate().all(|(i, token)| {
            let lower = token.to_lowercase();
            let first = i == 0 && sentence;
            token.bytes().all(|b| b.is_ascii_digit()) && token.len() <= 4
                || token.chars().count() <= 2 && token.is_ascii()
                || (first || token == lower)
                    && token.chars().all(char::is_alphabetic)
                    && words::is_ordinary(&lower)
        })
}

/// Whether nothing but punctuation separates two names.
pub(crate) fn touches(text: &str, a: &Range<usize>, b: &Range<usize>) -> bool {
    let (first, second) = if a.start <= b.start { (a, b) } else { (b, a) };
    text.get(first.end..second.start)
        .is_none_or(|between| !between.contains(char::is_alphanumeric))
}

/// Whether only a space or a hyphen separates two names.
fn joined(text: &str, a: &Range<usize>, b: &Range<usize>) -> bool {
    let (first, second) = if a.start <= b.start { (a, b) } else { (b, a) };
    text.get(first.end..second.start)
        .is_none_or(|between| matches!(between, "" | " " | "-" | "'" | ". "))
}

fn has_address_word(text: &str, range: &Range<usize>) -> bool {
    let start = text[..range.start]
        .char_indices()
        .rev()
        .take(SUPPORT)
        .last()
        .map_or(range.start, |(i, _)| i);
    let end = text[range.end..]
        .char_indices()
        .nth(SUPPORT)
        .map_or(text.len(), |(i, _)| range.end + i);
    // "one walk", "our house": words of every day until they have a capital.
    #[rustfmt::skip]
    const EVERYDAY: &[&str] = &[
        "walk", "way", "drive", "close", "court", "row", "grove", "hill", "house", "lane", "city", "town", "ville", "village", "commune", "passage", "cours", "building", "floor", "suite", "square", "villa", "domaine", "ship", "shipped", "via", "living", "place", "route", "voie", "row", "house", "largo",
    ];
    text[start..end]
        .split(|c: char| !c.is_alphabetic() && c != '-')
        .any(|word| {
            ADDRESS_WORDS.contains(&word.to_lowercase().as_str()) && !EVERYDAY.contains(&word)
        })
}

/// Whether a place is made of ordinary words followed by a short number, or is
/// one half of such a pair. Numbers of five digits may be postal codes, and a
/// number before its word may be the one of a house: neither is a label.
fn is_label(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let (before, after) = (&text[..range.start], &text[range.end..]);
    if after.starts_with(|c: char| c.is_alphanumeric() || c == '-') {
        return false;
    }
    let words = value.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &value[words.len()..];
    // The rest of a longer number, such as a telephone number.
    let goes_on = after
        .trim_start_matches([' ', '.', '/'])
        .starts_with(|c: char| c.is_ascii_digit());
    if !digits.is_empty() && goes_on {
        return false;
    }
    // The end of an identifier, such as the key of a social security number.
    let continues = before.trim_end().ends_with(|c: char| c.is_ascii_digit());
    if continues && !is_counted(words) {
        return false;
    }
    if words.is_empty() {
        let alone = (before.is_empty() || before.ends_with('\n'))
            && (after.is_empty() || after.starts_with(['\n', '\r']));
        // "INVOICE 2231", "4471,Rose garden chair"
        if (alone || is_counted(before)) && digits.len() <= 4 {
            return true;
        }
        let previous = before.strip_suffix(' ').unwrap_or_default();
        let previous = previous.rsplit(char::is_whitespace).next();
        let next = after.strip_prefix(' ').unwrap_or_default();
        let next = next.split(char::is_whitespace).next();
        // "answered 404 after", "1532 requests"
        return digits.len() <= 4
            && previous.is_some_and(|word| is_plain(word.trim_end_matches([',', ':'])))
            && next.is_some_and(|word| is_plain(word.trim_end_matches(['.', ','])));
    }
    let starts = before
        .trim_end_matches([' ', '"', '«'])
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, '.' | '!' | '?' | '\n'));
    let capital = words.starts_with(char::is_uppercase);
    let lower = words.to_lowercase();
    let ordinary = lower.split_whitespace().all(words::is_ordinary)
        && lower.split_whitespace().next_back().is_some_and(is_plain)
        && !words.chars().skip(1).any(char::is_uppercase);
    // "Tours 2024" and "Reading, 3 May" can be towns: a capital is only
    // explained by the start of a sentence, before a short number.
    let number = match digits.is_empty() {
        true => after
            .strip_prefix(' ')
            .unwrap_or_default()
            .split(|c: char| !c.is_alphanumeric())
            .next()
            .filter(|word| word.bytes().all(|b| b.is_ascii_digit()))
            .unwrap_or_default(),
        false => digits,
    };
    let longest = if capital { 3 } else { 4 };
    ordinary && (!capital || starts) && (1..=longest).contains(&number.len())
}

/// Whether this is an ordinary word of three letters or more in lowercase.
fn is_plain(word: &str) -> bool {
    word.chars().count() >= 3 && word.chars().all(char::is_lowercase) && words::is_ordinary(word)
}

/// Whether a name seen only once its words had capitals can be trusted.
pub(crate) fn is_lowercase_name(text: &str, hit: &Hit) -> bool {
    const SURE: f32 = 0.9;
    let value = &text[hit.range.clone()];
    let place = hit.name == Name::Location && follows_preposition(&text[..hit.range.start]);
    (hit.name == Name::Person || place)
        && hit.probability >= SURE
        && !value.contains(char::is_uppercase)
        // Where the dictionaries say nothing, the lists of names must.
        && (is_french_or_english(text, &hit.range)
            || place
            || value.split([' ', '-']).any(|word| is_given(word) || is_family(word)))
        && value
            .split([' ', '-'])
            .any(|word| !words::is_ordinary(word))
}

/// Whether the word before a name is one that places follow.
pub(crate) fn follows_preposition(before: &str) -> bool {
    let word = before
        .trim_end()
        .rsplit(|c: char| !c.is_alphabetic())
        .next();
    let word = word.unwrap_or_default().to_lowercase();
    matches!(
        word.as_str(),
        "à" | "a"
            | "de"
            | "d"
            | "du"
            | "au"
            | "aux"
            | "en"
            | "vers"
            | "depuis"
            | "sur"
            | "pour"
            | "par"
            | "via"
            | "chez"
            | "dans"
            | "entre"
            | "et"
            | "ou"
            | "puis"
            | "from"
            | "to"
            | "in"
            | "at"
            | "near"
            | "around"
            | "towards"
            | "through"
            | "between"
            | "and"
            | "or"
            | "then"
            | "leaving"
            | "visiting"
            | "quitter"
            | "visiter"
            | "habite"
    )
}

/// The unbroken run a name belongs to, such as a host name or a file name.
fn word_around<'t>(text: &'t str, range: &Range<usize>) -> &'t str {
    let part = |c: char| c.is_alphanumeric() || ".-".contains(c);
    let start = text[..range.start]
        .char_indices()
        .rev()
        .take(100)
        .take_while(|(_, c)| part(*c))
        .last()
        .map_or(range.start, |(i, _)| i);
    let end = text[range.end..]
        .char_indices()
        .find(|(_, c)| !part(*c))
        .map_or(text.len(), |(i, _)| range.end + i);
    &text[start..end]
}

pub(crate) fn score(text: &str, hit: &Hit) -> f32 {
    let value = &text[hit.range.clone()];
    let written_as_name = value.contains(char::is_uppercase) && value.chars().count() >= 3;
    if hit.probability >= CONFIDENT && written_as_name {
        0.9 * hit.probability
    } else {
        DOUBTFUL_SCORE
    }
}

/// Most people tried at once, to bound the size of the expression.
const MAX_PEOPLE: usize = 200;

/// Names given away by e-mail addresses: `jean.dupont@...` tells that
/// "jean dupont" is a person, in any case and in both orders.
pub(crate) fn from_addresses(
    text: &str,
    findings: &[Finding],
    original: &str,
) -> Vec<Range<usize>> {
    let mut patterns: Vec<String> = findings
        .iter()
        .filter(|finding| finding.entity == "EMAIL_ADDRESS")
        .filter_map(|finding| {
            let local = original
                .get(finding.range.clone())?
                .split(['@', '%', '&', '\\', ' '])
                .next()?;
            let (first, last) = local.split_once(['.', '_'])?;
            let plain =
                |part: &str| part.len() >= 3 && part.bytes().all(|b| b.is_ascii_alphabetic());
            (plain(first) && plain(last)).then(|| {
                let (first, last) = (loose(first), loose(last));
                format!(r"{first}[ \t]+{last}|{last},?[ \t]+{first}")
            })
        })
        .collect();
    patterns.sort();
    patterns.dedup();
    patterns.truncate(MAX_PEOPLE);
    if patterns.is_empty() {
        return Vec::new();
    }
    let expression = format!(r"\b(?:{})\b", patterns.join("|"));
    let compiled: Result<Regex, _> = RegexBuilder::new(&expression)
        .case_insensitive(true)
        .build();
    compiled
        .map(|regex| regex.find_iter(text).map(|m| m.range()).collect())
        .unwrap_or_default()
}

/// Accents are lost in addresses.
fn loose(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| match c {
            'a' => "[aàâäáãå]".to_owned(),
            'c' => "[cçč]".to_owned(),
            'e' => "[eéèêëę]".to_owned(),
            'i' => "[iîïíı]".to_owned(),
            'n' => "[nñń]".to_owned(),
            'o' => "[oôöóøõ]".to_owned(),
            's' => "[sšś]".to_owned(),
            'u' => "[uùûüú]".to_owned(),
            'z' => "[zžźż]".to_owned(),
            _ => c.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left of one place reported by a model.
    fn kept(text: &str, places: &[&str]) -> usize {
        let mut hits: Vec<Hit> = places
            .iter()
            .filter_map(|place| {
                let start = text.find(place)?;
                Some(Hit {
                    range: start..start + place.len(),
                    name: Name::Location,
                    probability: 0.99,
                })
            })
            .collect();
        assert_eq!(hits.len(), places.len());
        drop_labels(text, &mut hits);
        hits.len()
    }

    #[test]
    fn labels_and_their_numbers_are_not_places() {
        for (text, places) in [
            (
                "HTTP 502 after 30000 ms on port 8443",
                &["port 8443"] as &[_],
            ),
            ("Chapitre 3, page 1180", &["Chapitre", "page 1180"]),
            ("Tableau 4, ligne 210", &["Tableau 4"]),
            ("office opens at 09:00, queue 12", &["queue 12"]),
            ("The server answered 404 after 120 ms", &["404"]),
        ] {
            assert_eq!(kept(text, places), 0, "{text}");
        }
    }

    #[test]
    fn letters_and_short_numbers_are_no_place() {
        for (text, place) in [
            ("The exam is in room B", "room B"),
            ("Quel port ?", "Quel port"),
            ("avec un grand C", "C"),
            ("Quel port ?\n8443", "8443"),
        ] {
            assert_eq!(kept(text, &[place]), 0, "{text}");
        }
    }

    #[test]
    fn large_towns_are_dropped_unless_they_locate_somebody() {
        for (text, place) in [
            ("on se retrouve à Bologne jeudi", "Bologne"),
            ("3 nuits à Bologne", "3 nuits à Bologne"),
            ("Firefox 128 crashes", "Firefox 128"),
            ("rendez-vous Gare de Nantes", "Gare de Nantes"),
        ] {
            assert_eq!(kept(text, &[place]), 0, "{text}");
        }
        for (text, place) in [
            ("née en 1980 à Bologne", "Bologne"),
            ("elle habite Bologne", "Bologne"),
            ("40121 Bologne", "Bologne"),
            ("on se retrouve à Bressuire", "Bressuire"),
        ] {
            assert_eq!(kept(text, &[place]), 1, "{text}");
        }
    }

    #[test]
    fn places_made_of_ordinary_words_are_kept() {
        for (text, place) in [
            ("j'habite à lyon", "lyon"),
            ("livrer au 14 rue du four", "14 rue du four"),
            ("livrer au 14 rue du four", "14"),
            ("bâtiment 4, 2 rue haute", "bâtiment 4"),
            ("envoyer à tours 37000", "tours 37000"),
            ("Tours 37000", "Tours"),
            ("Tours 2024", "Tours 2024"),
            ("Reading, 3 May", "Reading"),
            ("Elle part pour Sens 3 jours", "Sens"),
            ("he lives near gate 12", "gate 12"),
            ("mobile 061 234 567", "mobile 061"),
            ("sécu 2 89 04 59 649 799 clé 14", "clé 14"),
        ] {
            assert_eq!(kept(text, &[place]), 1, "{text}");
        }
        assert_eq!(kept("porte 12, Lyon", &["porte 12", "Lyon"]), 2);
        assert_eq!(kept("table 12, Millau", &["table 12", "Millau"]), 2);
    }
}
