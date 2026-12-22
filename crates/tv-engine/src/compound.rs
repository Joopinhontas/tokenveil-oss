//! Identifiers made of several pieces, one of which nothing explains.
//!
//! `nginx-ingress-02` says nothing. `billing-kowalik-02` names a customer. An
//! identifier is cut at its signs and at its capitals, each piece is
//! explained by the words of software and the dictionaries, and the whole is
//! masked when one piece is not. Where the text says that a name was chosen by
//! somebody (a project, a cluster, a folder of `/srv`), an ordinary word is no
//! explanation either: `orchid-clinic` is a customer.
//!
//! Names of code (functions, fields, packages, files of source) are chosen by
//! programmers for everybody and stay in clear.

use std::ops::Range;

use crate::pattern::Regex;

use crate::hosts::is_public;
use crate::lexicon::is_large_town;
use crate::names::TECHNOLOGY;
use crate::plausible::is_uuid;
use crate::scan::{Finding, IDENTIFIER, NOT_SWEPT};
use crate::technical::{explain, is_public_site, Piece};

/// Names chosen by an organisation: machines, projects, databases, folders.
pub(crate) const RESOURCE: &str = "HOSTNAME";
/// References, with capitals and digits.
pub(crate) const REFERENCE: &str = "CUSTOMER_REF";

/// What stands right before a name that somebody chose.
const CHOSEN: &str = concat!(
    r#"(?i)(?:"#,
    // project_id = "x", "projectId": "x", namespace: x, Initial Catalog=x
    r#"(?:^|[\s"'`{(,;?&])(?:\w{1,20}_)?(?:project(?:[ _-]?(?:id|name))?|projet|proyecto|projekt|progetto|namespace|cluster(?:[ _-]?name)?|context|tenant(?:[ _-]?id)?|workspace|bucket(?:[ _-]?name)?|dbname|database|initial catalog|service_name|sid|client_id|ssid|stack(?:[ _-]?name)?|site|organization|organisation|org|team|realm|server|serveur|host(?:name)?|machine|nom de domaine|domain)["'`]?[ \t]*[:=][ \t]*["'`]?"#,
    // the base `x`, serveur x, database x
    r"|(?-u:\b)(?:base|database|db|server|serveur|cluster|namespace|bucket|machine|host|project|projet|projekt|tenant|workspace|schema|repo|repository|dépôt)[ \t]+[`'\x22«]?|(?:repository|repo|dépôt|checkout|clone)[: ]{1,2}(?:[\w.-]+/)?",
    // kubectl -n x, helm upgrade x, docker context use x
    r"|(?:kubectl|helm|oc|k9s|stern|flux|argocd)[^\n|;]*?[ ](?:-n|--namespace|--context|--cluster)[ =]",
    r"|helm (?:get \w+|upgrade|install|uninstall|status|history|rollback|diff upgrade)(?: -{1,2}[\w-]+)* ",
    r"|(?:kubectl|docker) (?:cordon|drain|uncordon|config use-context|context use) ",
    r"|(?:psql|pg_dump|createdb|dropdb|mysql|mysqldump|mongodump)(?: -{1,2}[\w-]+(?:[ =][^\s-]\S*)?)* ",
    // folders of data and of projects
    r"|(?:^|[\s\x22'`(=:])(?:/(?:srv|opt|mnt|data|media|var/www|var/www/html|backup|backups)|(?:~|/home/[\w.-]+|/Users/[\w.-]+)/(?:\.ssh|projects?|projets?|code|dev|src|work|workspace|repos?|git|sites|Documents|Desktop|Bureau|Sites|clients))/",
    r"|(?:^|/)(?:tenants|clients|customers|overlays|partners|partenaires|projets|donn[ée]es|partages|shares)/",
    // git@host:owner/repository
    r"|git@[\w.-]+:(?:[\w.-]+/)?",
    // images, buckets, topics, shares
    r"|(?:ghcr\.io|docker\.io|quay\.io|registry\.gitlab\.com|gcr\.io)/|(?:s3|gs|abfss?|wasbs?)://|ntfy\.sh/|(?:^|[\s\x22'`(=])//",
    // postgres://user:password@host/base
    r"|(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|sqlserver|amqps?)://[^\s/]+/",
    r")$",
);

/// What stands right before the name of an account.
const ACCOUNT: &str = r#"(?i)(?:(?:^|[\s"'`{(,;?&\[])(?:ansible_user|user(?:name)?|usr|login|account|owner|role|db_user|pguser|sudo_user|connect to|identity|run as|runas)["'`]?(?:[ \t]*[:=][ \t]*|[ \t]+(?:for|name)?[ \t]*)["'`]?|(?:login|logged in|session|sign-?in|auth(?:entication)?) (?:ok|failed|opened|closed|succeeded|success|failure|denied|accepted) (?:for|by|from)(?: user)? ["'`]?)$"#;

/// What says that the next code is a reference of somebody.
const REFERRED: &str = r"(?i)(?:^|[^\p{L}])(?:r[ée]f(?:[ée]rence)?s?|reference|dossier|contratto(?: n\.)?|contrato|fattura|factura|order|commande|invoice|facture|devis|quote|preventivo|fattura|rechnung|vertrag(?:snr|snummer)?|contract|contrat|avtalet|job|waybill|tracking|suivi|colis|parcel|case|file|filed under|claim|ticket no|agent|mat(?:ricule)?|badge|asset|laptop|poste|printer|imprimante|booking|reservation|receipt|re[çc]u|bon|livraison|delivery|auto|autorisation|code|id|endtoendid|n[°ºo]|nr|no|num[ée]ro|number|№)(?:[ ]\p{L}{3,12}[ ](?:is|est|:))?\.?[ \t]*(?:is|est|:|=|#|n[°ºo]\.?|nr\.?)?[ \t]*[\x22'`(<>]*$";

/// The same for a code without any sign, such as `J1898`: fewer words, since a
/// model and an error are written so.
const FOLLOWED: &str = r"(?i)(?:^|[^\p{L}])(?:job|waybill|auto|autorisation|mat(?:ricule)?|tracking|suivi|colis|parcel|order|commande|booking|reservation|r[ée]servation|dossier|contrat|contract|badge|receipt|re[çc]u|livraison|facture|invoice|devis|quote)\.?[ \t]*(?:is|est|:|=|#|n[°ºo]\.?|nr\.?)?[ \t]*$";

/// Files that hold data. The others hold code or documentation.
#[rustfmt::skip]
const DATA_FILES: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ods", "odt", "csv", "tsv", "sql", "dump", "bak", "jpg", "jpeg", "png", "heic", "zip", "rar", "7z", "eml", "msg", "ppt", "pptx", "p12", "pfx", "pem", "key", "crt", "ovpn", "mp4", "mov", "mp3", "wav", "xml", "txt", "gz", "tar",
];

pub(crate) fn is_data_file(extension: &str) -> bool {
    DATA_FILES.contains(&extension)
}

pub(crate) fn is_file(extension: &str) -> bool {
    is_data_file(extension) || extension.len() > 1 && CODE_FILES.contains(&extension)
}

/// Files of source and of settings, whose names are code.
#[rustfmt::skip]
const CODE_FILES: &[&str] = &[
    "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "svelte", "vue", "go", "java", "kt", "c", "h", "cc", "cpp", "hpp", "cs", "rb", "php", "pl", "pm", "sh", "bash", "zsh", "ps1", "lua", "swift", "scala", "css", "scss", "html", "htm", "md", "rst", "json", "jsonc", "yaml", "yml", "toml", "ini", "cfg", "conf", "lock", "tf", "tfvars", "tmpl", "tpl", "j2", "map", "wasm", "so", "dll", "exe", "svg", "ico", "woff", "woff2", "log", "pid", "sock", "service", "timer", "target", "socket", "mount", "git", "d", "o", "a", "in", "ac", "am", "mk", "nix", "gradle", "jar", "war", "class", "proto", "graphql", "ipynb", "page", "vcproj", "cmd", "bat", "man", "gif", "webp",
];

/// Those of the files above that hold the settings of one place.
const SETTINGS_FILES: &[&str] = &[
    "yaml", "yml", "json", "conf", "env", "toml", "tfvars", "ini", "cfg", "log",
];

/// Ends of public names. Those that are also words of code need a context.
#[rustfmt::skip]
const DOMAINS: &[&str] = &[
    "com", "org", "net", "fr", "de", "ch", "be", "lu", "eu", "uk", "ie", "es", "pt", "nl", "at", "pl", "cz", "se", "dk", "fi", "ca", "us", "au", "nz", "jp", "cn", "kr", "br", "mx", "ar", "cl", "co", "pe", "ma", "tn", "dz", "sn", "ci", "cm", "ga", "za", "ng", "ke", "gh", "tr", "ru", "ua", "ro", "hu", "gr", "bg", "hr", "si", "sk", "rs", "ee", "lv", "lt", "il", "ae", "sa", "sg", "my", "id", "ph", "vn", "th", "hk", "tw", "pk", "lk", "info", "biz", "coop", "pro", "io", "ai", "app", "dev", "cloud", "tech", "shop", "store", "online", "site", "xyz", "agency", "studio", "health", "bzh", "paris", "alsace", "corsica", "quebec", "example",
];
const CODE_DOMAINS: &[&str] = &["in", "it", "is", "me", "to", "so", "no", "tv", "cc", "gg"];

/// First labels of the machines of an organisation, where `www` and `docs`
/// are for everybody.
#[rustfmt::skip]
const PRIVATE_LABELS: &[&str] = &[
    "git", "gitlab", "erp", "crm", "intranet", "extranet", "api", "login", "sso", "auth", "k8s", "kube", "db", "sql", "mail", "smtp", "imap", "pop", "mx", "ftp", "sftp", "portail", "portal", "vpn", "admin", "cms", "app", "apps", "staging", "preprod", "recette", "dev", "test", "registry", "ged", "sms", "webmail", "nas", "backup", "jira", "wiki", "grafana", "prometheus", "vault", "ci", "jenkins", "nextcloud", "cloud", "remote", "bastion", "gw", "gateway", "ns1", "ns2", "ldap", "ad", "rds", "redis", "internal", "prod", "ext", "srv", "espace", "clients", "client",
];

/// Names looked for again in the rest of their text.
const MAX_REPEATED: usize = 200;

/// The other places of the names found, where nothing announces them:
/// `pve-hangar` in `UPID:pve-hangar:0004F2`.
pub(crate) fn repeat(text: &str, findings: &mut Vec<Finding>) {
    let mut seen: Vec<(&str, &'static str, f32)> = Vec::new();
    for finding in findings.iter() {
        let value = &text[finding.range.clone()];
        let named = finding.entity == RESOURCE
            && value.len() >= 5
            && value.contains(['-', '_', '.'])
            && value.contains(char::is_alphabetic);
        if named && !seen.iter().any(|(known, ..)| *known == value) {
            seen.push((value, finding.entity, finding.score));
        }
        if seen.len() == MAX_REPEATED {
            break;
        }
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    for (value, entity, score) in seen {
        for (at, _) in text.match_indices(value) {
            let end = at + value.len();
            if edge(text[..at].chars().next_back()) && edge(text[end..].chars().next()) {
                findings.push(Finding {
                    range: at..end,
                    entity,
                    score,
                });
            }
        }
    }
}

pub(crate) struct Compound {
    token: Regex,
    chosen: Regex,
    account: Regex,
    referred: Regex,
    followed: Regex,
}

impl Compound {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        Ok(Self {
            token: Regex::new(r"[\p{L}\p{N}]+(?:[-_./]?[\p{L}\p{N}]+)*")?,
            chosen: Regex::new(CHOSEN)?,
            account: Regex::new(ACCOUNT)?,
            referred: Regex::new(REFERRED)?,
            followed: Regex::new(FOLLOWED)?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>, &'static str, f32)) {
        for m in self.token.find_iter(text) {
            let token = m.as_str();
            // Words of sentences, the most frequent case by far.
            let plain = is_plain(token) && !is_code_of_digits(token);
            if token.len() < 5 || plain && !self.may_be_chosen(text, m.start()) {
                continue;
            }
            for part in segments(text, m.range()) {
                if let Some((range, entity, score)) = self.judge(text, part) {
                    found(range, entity, score);
                }
            }
        }
    }

    /// Whether the line before can announce a name: cheaper than the regexes.
    fn may_be_chosen(&self, text: &str, at: usize) -> bool {
        text[..at].ends_with(['=', '/', '`', '"', '\'']) || {
            let before = text[..at].trim_end_matches([' ', '"', '\'', '`', '«']);
            before.ends_with([':', '=']) || text[..at].ends_with(" `")
        }
    }

    /// Whether the name of a file that holds data says whose they are.
    fn is_document(&self, before: &str, stem: &str) -> bool {
        // The files that a page links to are named by its author.
        let path = before
            .rsplit([' ', '(', '"', '\'', '\n', '\t'])
            .next()
            .unwrap_or_default();
        let linked = path.contains("://")
            || path.contains('/') && before[..before.len() - path.len()].ends_with('(')
            || path.contains('/') && before.contains("=\"");
        let worst = worst(stem);
        let chosen = worst >= Piece::Word && self.chosen.is_match(before);
        chosen || !linked && worst >= Piece::Unknown && pieces(stem).count() > 1
    }

    fn judge(&self, text: &str, range: Range<usize>) -> Option<(Range<usize>, &'static str, f32)> {
        let token = &text[range.clone()];
        let before = line_before(text, range.start);
        let after = &text[range.end..];
        if token.len() < 4 || token.len() > 120 || is_uuid(token) {
            return None;
        }
        if let Some(host) = domain(token) {
            return is_private_host(text, before, token, host, after)
                .then_some((range, RESOURCE, IDENTIFIER));
        }
        if is_code(before, token, after) {
            return None;
        }
        if let Some((stem, end)) = token.rsplit_once('.') {
            let end = end.to_lowercase();
            let end = end.as_str();
            if DATA_FILES.contains(&end) {
                let stem_range = range.start..range.start + stem.len();
                return self
                    .is_document(before, stem)
                    .then(|| (without_generic_ends(text, stem_range), RESOURCE, IDENTIFIER));
            }
            // `tenants/casa-figueiredo.yaml`: settings are named after a customer.
            if SETTINGS_FILES.contains(&end) && stem.contains('-') && has_name(stem) {
                let stem_range = range.start..range.start + stem.len();
                return Some((stem_range, RESOURCE, IDENTIFIER));
            }
            if CODE_FILES.contains(&end) {
                return None;
            }
        }
        // `INV_OakRidgeVet_88214 (1).pdf`
        if is_numbered_copy(after) {
            return self
                .is_document(before, token)
                .then_some((range, RESOURCE, IDENTIFIER));
        }
        let worst = worst(token);
        if self.account.is_match(before) {
            // `user=etl_hafen`. A lone word is judged by the rules of accounts.
            let composed = token.contains(['_', '.', '-']);
            return (composed
                && token.contains(char::is_lowercase)
                && worst >= Piece::Word
                && !token.contains(".."))
            .then_some((range, "SYSTEM_USER", IDENTIFIER));
        }
        if worst >= Piece::Word
            && !(before.contains("git@") && is_known_repository(after))
            && self.chosen.is_match(before)
        {
            let composed = token.contains(['-', '_']) || is_camel(token);
            let folder = before.ends_with('/');
            let strong = worst >= Piece::Unknown || composed;
            return (strong && (composed || folder || is_assigned(before)))
                .then_some((range, RESOURCE, IDENTIFIER));
        }
        let capitals = token.contains(|c: char| c.is_ascii_uppercase());
        let digits = token.contains(|c: char| c.is_ascii_digit());
        let lower = token.contains(char::is_lowercase);
        if capitals && digits && !lower {
            let labelled = match is_plain(token) {
                true => &self.followed,
                false => &self.referred,
            };
            return (is_reference(token)
                || is_labelled_reference(token)
                    && !is_about_a_model(before)
                    && labelled.is_match(before))
            .then_some((range, REFERENCE, IDENTIFIER));
        }
        if token.contains('.') || !token.contains(['-', '_']) {
            return None;
        }
        // `osprey-live`, `quill_prod`
        let parts: Vec<&str> = token.split(['-', '_']).collect();
        let last = parts.last().copied().unwrap_or_default();
        let staged = matches!(
            last,
            "prod" | "live" | "staging" | "preprod" | "recette" | "uat"
        );
        if staged && worst >= Piece::Word && parts.len() <= 3 {
            return Some((range, RESOURCE, IDENTIFIER));
        }
        // `rke2-orchid-1`: the number of a machine or of a container.
        let ranked = token.contains('-')
            && parts.len() >= 3
            && parts[0].len() > 2
            && (1..=2).contains(&last.len())
            && last.bytes().all(|b| b.is_ascii_digit())
            && parts
                .iter()
                .any(|part| part.len() >= 5 && explain(part) >= Piece::Word);
        // `aubonne-prod-1`, `quinlan-freight`: a piece is a name or is nothing.
        // Fields are often joined by `_` from words that no list holds.
        let least = match token.contains('-') {
            true => Piece::Unknown,
            false => Piece::Name,
        };
        let name = pieces(token)
            .any(|piece| piece.len() >= 5 && explain(&piece) >= least && !is_large_town(&piece));
        let found = name || ranked;
        // Nothing around it says that it is a name: masked, but not certain.
        (found && token.is_ascii() && !capitals && !is_model(&parts))
            .then_some((range, RESOURCE, NOT_SWEPT))
    }
}

/// `elkhoury_saoirse` in `scan_elkhoury_saoirse_contract_signed`: what the
/// document is stays in clear, whose it is does not.
fn without_generic_ends(text: &str, range: Range<usize>) -> Range<usize> {
    let mut parts = segments_of(text, range.clone());
    let generic = |part: &Range<usize>| {
        let word = text[part.clone()].to_lowercase();
        word.chars().all(char::is_alphabetic) && word.len() > 2 && explain(&word) == Piece::Software
    };
    while parts.first().is_some_and(generic) {
        parts.remove(0);
    }
    while parts.last().is_some_and(generic) {
        parts.pop();
    }
    match (parts.first(), parts.last()) {
        (Some(first), Some(last)) => first.start..last.end,
        _ => range,
    }
}

/// The parts between `_` and `-`.
fn segments_of(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let mut at = range.start;
    text[range]
        .split(['_', '-', '.'])
        .map(|part| {
            let start = at;
            at += part.len() + 1;
            start..start + part.len()
        })
        .collect()
}

/// `/linux.git` after its owner: a program that everybody knows.
fn is_known_repository(after: &str) -> bool {
    let name = after.strip_prefix('/').and_then(|after| {
        after
            .split(|c: char| !c.is_alphanumeric() && c != '-')
            .next()
    });
    name.is_some_and(|name| name == "linux" || TECHNOLOGY.contains(&name))
}

/// Whether a piece is a name, or a long word that nothing explains.
fn has_name(token: &str) -> bool {
    token.is_ascii()
        && !token.contains(|c: char| c.is_ascii_uppercase())
        && pieces(token).any(|piece| {
            piece.len() >= 5 && explain(&piece) >= Piece::Unknown && !is_large_town(&piece)
        })
}

/// `mixtral-8x7b`: a model, with the number of its parameters.
/// Families of public models.
#[rustfmt::skip]
const MODELS: &[&str] = &[
    "claude", "gpt", "chatgpt", "codex", "gemini", "gemma", "mistral", "mixtral", "ministral", "magistral", "codestral", "devstral", "pixtral",
    "voxtral", "llama", "codellama", "qwen", "qwq", "deepseek", "phi", "grok", "kimi", "glm", "minimax", "granite", "nemotron", "starcoder",
    "voyage", "whisper", "dall", "sora", "imagen", "veo", "nova", "titan", "olmo", "falcon", "command", "cohere", "rerank", "embed", "embedding",
    "bge", "nomic", "jina", "smollm", "internlm", "ernie", "hunyuan", "yi", "flux", "o",
];

/// What follows the family.
#[rustfmt::skip]
const VERSIONS: &[&str] = &[
    "opus", "sonnet", "haiku", "fable", "instant", "latest", "preview", "turbo", "mini", "nano", "micro", "flash", "lite", "pro", "ultra", "max",
    "large", "medium", "small", "tiny", "base", "chat", "coder", "code", "vision", "audio", "realtime", "instruct", "thinking", "reasoner",
    "reasoning", "experimental", "exp", "multilingual", "distill", "moe", "scout", "maverick", "r", "plus", "fast", "heavy", "sol", "terra", "luna", "astra",
];

fn is_family_of_models(part: &str) -> bool {
    MODELS.contains(&part.trim_end_matches(|c: char| c.is_ascii_digit()))
}

/// `70b`, `8x7b`
fn is_size(part: &str) -> bool {
    part.strip_suffix('b').is_some_and(|size| {
        !size.is_empty() && size.bytes().all(|b| b.is_ascii_digit() || b == b'x')
    })
}

/// `claude-sonnet-4-5`, `codestral-latest`, `qwen3-8b-instruct`: the family
/// then what every company calls its versions. `claude-dupont` is somebody.
fn is_model(parts: &[&str]) -> bool {
    let is_version = |part: &&str| {
        VERSIONS.contains(part)
            || explain(part) <= Piece::Software
            || is_size(part)
            || is_family_of_models(part)
    };
    parts.iter().any(|part| is_family_of_models(part)) && parts.iter().all(is_version)
        || parts
            .iter()
            .any(|part| matches!(*part, "instruct" | "gguf" | "embed") || is_size(part))
}

/// The same for a word as written: `GLM-4.6`, `llama-4-maverick-17b-128e`.
pub(crate) fn is_public_model(word: &str) -> bool {
    let word = word.to_lowercase();
    let parts: Vec<&str> = word.split(['-', '_', '.']).collect();
    parts.len() > 1 && parts.iter().any(|part| is_family_of_models(part)) && is_model(&parts)
}

/// `BashOutput`, `KillShell`: words of every program, joined by their capitals.
pub(crate) fn is_program_name(word: &str) -> bool {
    is_camel(word)
        && word.bytes().all(|b| b.is_ascii_alphabetic())
        && split_capitals(word).iter().all(|piece| piece.len() > 2)
        && worst(word) <= Piece::Software
}

/// ` (1).pdf`
fn is_numbered_copy(after: &str) -> bool {
    let rest = after
        .strip_prefix(" (")
        .and_then(|rest| rest.split_once(")."));
    rest.is_some_and(|(number, end)| {
        number.len() <= 2
            && number.bytes().all(|b| b.is_ascii_digit())
            && DATA_FILES.iter().any(|known| end.starts_with(known))
    })
}

/// `J1898`
fn is_code_of_digits(token: &str) -> bool {
    token.len() <= 16
        && token
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && token.contains(|c: char| c.is_ascii_digit())
        && token.contains(|c: char| c.is_ascii_uppercase())
}

/// The value of an assignment, where a lone word is a name too.
fn is_assigned(before: &str) -> bool {
    before
        .trim_end_matches(['"', '\'', '`', ' '])
        .ends_with(['=', ':'])
}

fn line_before(text: &str, at: usize) -> &str {
    let from = text.ceil_char_boundary(at.saturating_sub(160));
    let line = &text[from..at];
    line.rsplit('\n').next().unwrap_or(line)
}

/// Letters of one case without any sign.
fn is_plain(token: &str) -> bool {
    !token.contains(['-', '_', '.', '/'])
}

fn is_camel(token: &str) -> bool {
    token.contains(char::is_lowercase) && token.chars().skip(1).any(char::is_uppercase)
}

/// The parts of a path, or the whole of a code with a slash (`MV-0921/4`).
fn segments(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let token = &text[range.clone()];
    let code = !token.contains(char::is_lowercase) && token.contains(|c: char| c.is_ascii_digit());
    if code || !token.contains('/') {
        return vec![range];
    }
    let mut at = range.start;
    token
        .split('/')
        .map(|part| {
            let start = at;
            at += part.len() + 1;
            start..start + part.len()
        })
        .filter(|part| part.len() >= 4)
        .collect()
}

/// The pieces between signs and capitals, in lowercase.
pub(crate) fn pieces(token: &str) -> impl Iterator<Item = String> + '_ {
    token
        .split(|c: char| !c.is_alphanumeric())
        .flat_map(split_capitals)
        .filter(|piece| !piece.is_empty())
        .map(str::to_lowercase)
}

/// `OakRidgeVet` in three, `HTTPServer` in two, `KOWALIK` in one.
fn split_capitals(word: &str) -> Vec<&str> {
    let letters: Vec<(usize, char)> = word.char_indices().collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for window in 1..letters.len() {
        let (at, c) = letters[window];
        let previous = letters[window - 1].1;
        let next = letters.get(window + 1).map(|(_, c)| *c);
        let opens = c.is_uppercase()
            && (previous.is_lowercase()
                || previous.is_uppercase() && next.is_some_and(char::is_lowercase));
        if opens {
            parts.push(&word[start..at]);
            start = at;
        }
    }
    parts.push(&word[start..]);
    parts
}

pub(crate) fn worst(token: &str) -> Piece {
    pieces(token)
        .map(|piece| explain(&piece))
        .max()
        .unwrap_or(Piece::Neutral)
}

/// Functions, fields, constants, options, packages.
fn is_code(before: &str, token: &str, after: &str) -> bool {
    let key = [":", "=", "\":", "':", "`:", " ="]
        .iter()
        .any(|end| after.starts_with(end))
        && !after.starts_with("://")
        && !after.starts_with("::")
        && !after[1..].starts_with(|c: char| c.is_ascii_digit());
    let call = after.starts_with(['(', '[', '!', '@', '$', '{', '*'])
        || after.starts_with("::")
        || after.starts_with('<') && !after.starts_with("</");
    let part = before.ends_with([
        '.', '$', '#', '%', '-', '<', '&', '*', '{', '\\', '+', '~', '_',
    ]) || before.ends_with("::")
        || before.ends_with("->")
        || before.ends_with('@')
            && before[..before.len() - 1]
                .ends_with(|c: char| c.is_whitespace() || "\"'`(".contains(c));
    #[rustfmt::skip]
    const PACKAGES: &[&str] = &[
        "import ", "from ", "require", "use ", "npm ", "npx ", "pnpm ", "yarn ", "pip ", "pip3 ", "cargo ", "apt ", "apt-get ", "brew ", "gem ", "go get ", "composer ", "extern crate", "#include", "uses:", "package ", "dpkg", "crates.io", "npmjs", "pypi",
    ];
    // `"maison-tavernier": {`: the entry of a customer, not a field.
    let key = key
        && !(after.starts_with(['"', '\''])
            && token.contains('-')
            && worst(token) >= Piece::Unknown);
    let start = before.trim_start_matches([' ', '\t', '>', '$', '#', '-', '*', '+', '`']);
    let package = PACKAGES.iter().any(|word| {
        start.starts_with(word)
            || before.contains(&format!(" {word}"))
                && word.ends_with(' ')
                && word.len() > 4
                && !matches!(*word, "from " | "import ")
    });
    let loaded = [
        "require('",
        "require(\"",
        "import('",
        "import(\"",
        "from '",
        "from \"",
    ]
    .iter()
    .any(|call| before.ends_with(call));
    let constant = token.contains('_')
        && !token.contains(char::is_lowercase)
        && !before.ends_with(['/', '"', '\'', ' ', '=']);
    key || call || part || package || loaded || constant
}

/// The registrable name of a host: `acme.co.uk` in `git.acme.co.uk`.
fn domain(token: &str) -> Option<&str> {
    let labels: Vec<&str> = token.split('.').collect();
    let last = labels.last()?.to_lowercase();
    let known = DOMAINS.contains(&last.as_str()) || CODE_DOMAINS.contains(&last.as_str());
    let whole = labels.len() >= 2
        && labels
            .iter()
            .all(|label| !label.is_empty() && !label.contains(['_', '/']));
    if !known || !whole {
        return None;
    }
    let second = labels[labels.len() - 2];
    let pair = last.len() == 2
        && labels.len() >= 3
        && matches!(
            second,
            "co" | "com" | "org" | "net" | "gov" | "gouv" | "ac" | "edu"
        );
    let kept = if pair { 3 } else { 2 };
    let length: usize = labels[labels.len() - kept..]
        .iter()
        .map(|l| l.len() + 1)
        .sum();
    Some(&token[token.len() + 1 - length..])
}

/// Whether a host is the one of an organisation: a service of its own, the
/// place of a host in a command, or the domain of an address in the text.
fn is_private_host(text: &str, before: &str, host: &str, domain: &str, after: &str) -> bool {
    let lower = domain.to_lowercase();
    let end = lower.rsplit('.').next().unwrap_or_default();
    if is_public(host)
        || is_public_site(&lower)
        || lower.ends_with(".example") && host.len() == domain.len()
    {
        return false;
    }
    let name = lower.split('.').next().unwrap_or_default();
    let worst = worst(name);
    if worst < Piece::Word || name.len() < 3 || is_camel(domain) {
        return false;
    }
    let head = host[..host.len() - domain.len()]
        .trim_end_matches('.')
        .to_lowercase();
    let service = head
        .split(['.', '-'])
        .any(|label| PRIVATE_LABELS.contains(&label));
    let linked = before.ends_with("://");
    let ported = after.starts_with(':') && after[1..].starts_with(|c: char| c.is_ascii_digit());
    #[rustfmt::skip]
    const PLACES: &[&str] = &[
        "host:", "hostname", "machine", "-connect", "server:", "ssh", "ping", "dig", "nslookup", "traceroute", "dns:", "cn=", "cn =", "server=", "host=", "server_name", "connect", "ftp", "lftp", "telnet", "portfolio", "domaine", "domain",
    ];
    let start = before.to_lowercase();
    let start = start.trim_end_matches([' ', '"', '\'', '\t']);
    let placed = PLACES.iter().any(|word| start.ends_with(word));
    let mailed = text.match_indices(domain).any(|(at, _)| {
        text[..at].ends_with('@') && text[..at - 1].ends_with(|c: char| c.is_alphanumeric())
    });
    let code = CODE_DOMAINS.contains(&end);
    if code && !(linked || placed || mailed || name.contains('-') && !head.is_empty()) {
        return false;
    }
    service || placed || mailed || ported || worst >= Piece::Unknown
}

/// `TGO-LT-0388`, `SM-2026-311`: three groups or more, with a number and
/// capitals that no list of software explains.
fn is_reference(token: &str) -> bool {
    let groups: Vec<&str> = token.split(['-', '/']).collect();
    let number = |group: &&str| group.bytes().all(|b| b.is_ascii_digit());
    let numbers = groups
        .iter()
        .filter(|group| number(group) && group.len() >= 2)
        .count();
    let capitals = groups
        .iter()
        .filter(|group| group.bytes().all(|b| b.is_ascii_uppercase()))
        .count();
    let first = groups.first().copied().unwrap_or_default();
    let unexplained = groups.iter().any(|group| {
        group.len() >= 3
            && group.bytes().all(|b| b.is_ascii_uppercase())
            && explain(&group.to_lowercase()) >= Piece::Word
    });
    let opens = first.bytes().all(|b| b.is_ascii_uppercase()) && !STANDARDS.contains(&first);
    !token.contains(['.', '_'])
        // A group of Windows, the same on every machine.
        && !token.starts_with("S-1-")
        && !groups.iter().any(|group| ALGORITHMS.contains(group))
        && groups.len() >= 3
        && opens
        && capitals >= 1
        && numbers >= 1
        && (unexplained
            || numbers >= 2
            // `PG-LT-0417`
            || capitals >= 2
                && groups
                    .iter()
                    .any(|group| number(group) && group.len() >= 3 && !group.starts_with("20")))
}

/// Bodies whose documents have numbers of the same form.
#[rustfmt::skip]
const STANDARDS: &[&str] = &["ISO", "IEC", "IEEE", "RFC", "EN", "DIN", "ANSI", "NF", "BS", "UL", "ASTM", "CVE", "CWE", "GHSA", "RHSA", "DSA", "USN", "FIPS", "NIST", "SP", "MIL", "UTF", "AES", "SHA", "TLS", "ECMA", "ITU", "ETSI", "GOST", "JIS", "EC", "UE", "COVID", "UTC", "GMT", "USB", "DDR"];

/// Ciphers, whose modes and lengths are written like a reference.
#[rustfmt::skip]
const ALGORITHMS: &[&str] = &["CAMELLIA", "ARIA", "SEED", "IDEA", "CAST5", "BLOWFISH", "RSA", "DSA", "ECDSA", "ECDH", "ECDHE", "DHE", "DES", "EDE3", "CHACHA20", "POLY1305", "GCM", "CCM", "CBC", "CTR", "CFB", "OFB", "ECB", "XTS", "SHA1", "SHA256", "SHA384", "SHA512", "MD5", "HMAC", "PKCS", "SM4", "KYBER", "MLKEM", "FFDHE"];

/// "part number ERJ-6", "error code E-4417": a thing that is sold or a failure.
fn is_about_a_model(before: &str) -> bool {
    let before = before.to_lowercase();
    [
        "part n", "part #", "model", " reason", " raison", " motif", " denial", " event ",
        "modèle", "chip", "sku", "error", "erreur", "exit",
    ]
    .iter()
    .any(|word| before.contains(word))
}

/// A code right after a word that announces one.
fn is_labelled_reference(token: &str) -> bool {
    let digits = token.bytes().filter(u8::is_ascii_digit).count();
    let first = token
        .split(|c: char| !c.is_ascii_uppercase())
        .next()
        .unwrap_or_default();
    digits >= 2 && token.len() >= 5 && !STANDARDS.contains(&first) && !token.contains(['_', '.'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        Compound::new()
            .unwrap()
            .find(text, |range, _, _| found.push(&text[range]));
        found.dedup();
        found
    }

    #[test]
    fn versions_of_public_models_stay_in_clear() {
        for text in [
            "claude-sonnet-5-5",
            "codestral-latest then voyage-code-3",
            "gemma-3-27b-it or qwen3-8b-instruct",
        ] {
            assert!(found(text).is_empty(), "{text}: {:?}", found(text));
        }
        assert_eq!(found("the claude-okonjo folder"), ["claude-okonjo"]);
        assert!(is_program_name("KillShell") && !is_program_name("DMcA"));
    }

    #[test]
    fn a_name_that_nothing_announces_is_a_doubt() {
        let score = |text: &str| {
            let mut scores = Vec::new();
            let compound = Compound::new().unwrap();
            compound.find(text, |_, _, score| scores.push(score));
            scores
        };
        assert_eq!(score("seen on quinlan-freight today"), [NOT_SWEPT]);
        assert_eq!(score("namespace: quinlan-freight"), [IDENTIFIER]);
    }

    #[test]
    fn names_with_an_unexplained_piece_are_found() {
        for (text, value) in [
            ("$ kubectl get pods -n pzhqyps-prod -o wide", "pzhqyps-prod"),
            ("helm get values orchid-clinic -n web", "orchid-clinic"),
            (
                "\"project_id\": \"rail-catering-409311\",",
                "rail-catering-409311",
            ),
            ("cd /srv/tiffin-route && ls", "tiffin-route"),
            (
                "image: ghcr.io/quillfeather-press/storefront:2",
                "quillfeather-press",
            ),
            ("base `coteaux_rct`", "coteaux_rct"),
            ("serveur pzhqyps-prod-1 (production)", "pzhqyps-prod-1"),
            ("INV_OakRidgeVet_88214.pdf", "INV_OakRidgeVet_88214"),
            (
                "wget https://git.pzhqyps.ch/erp/stock.git",
                "git.pzhqyps.ch",
            ),
            ("Laptop TGO-LT-0388 won't dock", "TGO-LT-0388"),
            ("référence CDO-RAV-112.", "CDO-RAV-112"),
        ] {
            assert_eq!(found(text), [value], "{text}");
        }
    }

    #[test]
    fn names_of_software_stay_in_clear() {
        for text in [
            "web-0 nginx-ingress eu-west-3 node_modules worker-1",
            "kubectl get pods -n kube-system",
            "helm upgrade ingress-nginx ingress-nginx/ingress-nginx",
            "cargo add pzhqyps-sys",
            "parse_pzhqyps(row)",
            "src/pzhqyps/import.rs:112",
            "ISO-8859-15 AES-256-GCM RFC-2616 MIL-STD-810 CVE-2024-3094",
            "see https://www.kernel.org/doc and docs.python.org",
            "fixes SHOP-20417",
            "postgres:16-alpine docker-entrypoint.sh",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }
}
