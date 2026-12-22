//! Secrets recognised by their shape or by the words of their line, whatever
//! the notation: prose, chats, command lines, network equipment, calls.

use std::ops::Range;

use crate::pattern::Regex;

use crate::handles::is_unknown_account;
use crate::keys::{is_common_word, is_shared_account, kind_of, Kind};
use crate::plausible::{
    is_identifier_path, is_reference, is_strong_password, looks_generated, looks_like_password,
    TECHNICAL,
};
use crate::words::{is_in_dictionary, is_ordinary};

/// Words that announce a secret, in the languages of our users.
const ANNOUNCEMENT: &str = concat!(
    r"(?i)(?-u:\b)(?:pass(?:word|wort|wd|phrase|code|e)?s?|pwd?|mdp|mots? de passe|phrase (?:secr[eè]te|de passe)|kennw[oö]rt(?:er)?|contrase[nñ]as?|clave",
    r"|senhas?|parola d'ordine|wachtwoord(?:en)?|has[lł]o|l[oö]senord|credentials?|creds|identifiants?|secret|token|jeton|api[ -]?key",
    r"|seed phrase|recovery phrase|(?:totp|2fa) (?:seed|secret)|(?:backup|recovery) codes?|codes? de secours",
    r"|cl[eé]s? (?:api|d'api|d'acc[eè]s|secr[eè]te|wifi|wi-fi|priv[eé]e|de licence)|(?:access|secret|private|signing|licen[sc]e|wifi|wi-fi|wpa|pre-shared) key",
    r"|code (?:wifi|wi-fi|d'acc[eè]s|secret)|(?:wifi|wi-fi|access) code)(?-u:\b)",
);

/// Words that come right before the value in a sentence.
#[rustfmt::skip]
const CONNECTIVES: &[&str] = &[
    "is", "was", "to", "est", "était", "etait", "c'est", "en", "par", "with", "devient", "now", "désormais", "maintenant", "toujours",
    "still", "used", "using", "utilise", "utiliser", "à", "donc", "currently", "actuellement", "ist", "lautet", "es", "era", "é", "è",
    "jest", "är", "er", "be", "becomes", "avec", "mit", "con", "→", "->", "=>", "=", "use", "try", "essaie", "essaye", "or", "ou", "and", "et",
    "remis", "mis", "als", "comme", "as",
];

/// Words that a passphrase does not contain and a sentence does.
#[rustfmt::skip]
pub(crate) const SENTENCE_WORDS: &[&str] = &[
    "the", "and", "for", "not", "are", "was", "has", "have", "been", "must", "should", "will", "can", "with", "from", "that", "this", "your",
    "our", "you", "they", "when", "then", "than", "too", "very", "only", "also", "still", "valid", "until", "required", "wrong", "invalid",
    "incorrect", "expired", "missing", "empty", "case", "sensitive", "stored", "hashed", "encrypted", "changed", "reset", "kept", "never",
    "always", "into", "using", "used", "same", "all", "any", "but", "before", "after", "each", "every", "set", "sent", "here", "there",
    "what", "which", "who", "how", "does", "did", "its", "his", "her", "now", "out", "per", "via", "one", "two", "long", "short", "least",
    "les", "des", "une", "est", "sont", "pour", "pas", "par", "sur", "dans", "avec", "sans", "qui", "que", "quoi", "dont", "doit", "peut",
    "sera", "été", "ete", "plus", "moins", "trop", "tout", "tous", "cette", "votre", "notre", "mon", "ton", "son", "nos", "vos", "aux",
    "expiré", "obligatoire", "requis", "incorrecte", "oublié", "changé", "stocké", "valable", "jamais", "toujours", "encore", "aussi",
    "der", "die", "das", "und", "ist", "nicht", "für", "mit", "von", "zum", "ein", "eine", "wird", "los", "las", "una", "para", "por",
    "password", "passwords", "passe", "token", "secret", "login", "user", "users", "account", "server", "compte", "serveur",
];

/// Words of network equipment and database commands between the name of a
/// secret and its value.
#[rustfmt::skip]
const FORMATS: &[&str] = &[
    "enc", "encrypted", "hashed", "hash", "ascii", "ascii-text", "hex", "md5", "sha", "sha1", "sha256", "sha512", "scrypt", "plain",
    "plaintext", "plain-text", "clear", "cleartext", "clear-text", "cipher", "irreversible-cipher", "simple", "by", "unencrypted",
    "encrypted-password", "hmac-md5", "hmac-sha-256", "aes", "des", "priv", "auth", "level",
];

/// Words searched after and before an announcement.
const AFTER: usize = 20;
const BEFORE: usize = 14;

pub(crate) struct Context {
    announcement: Regex,
    flag: Regex,
    quoted: Regex,
    secret_word: Regex,
    account: Regex,
    pair: Regex,
    heading: Regex,
}

/// A run between spaces, without the punctuation around it.
#[derive(Clone)]
struct Word<'t> {
    start: usize,
    core: &'t str,
    raw: &'t str,
}

impl Word<'_> {
    fn range(&self) -> Range<usize> {
        self.start..self.start + self.core.len()
    }

    fn quoted(&self) -> bool {
        self.raw.starts_with(QUOTES)
            && self
                .raw
                .trim_end_matches(['.', ',', ';', ')', ':', '!'])
                .ends_with(QUOTES)
    }
}

const QUOTES: &[char] = &['"', '\'', '`', '«', '*', '“', '”'];

impl Context {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        Ok(Self {
            announcement: Regex::new(ANNOUNCEMENT)?,
            flag: Regex::new(
                r#"(?-u:\b)(\w[\w.-]*)(?:\s[^\n|;&]*?)??\s-([paPwWkx])\s+(?:'([^'\n]+)'|"([^"\n]+)"|([^\s'"|;&]+))"#,
            )?,
            quoted: Regex::new(r#"'([^'\n]{5,80})'|"([^"\n]{5,80})"|`([^`\n]{5,80})`"#)?,
            secret_word: Regex::new(
                r"(?i)pass(?:word|wd|phrase|code|wort)?(?:[^a-z]|$)|pwd|mdp|credential|secret|login|auth|sign_?in",
            )?,
            pair: Regex::new(
                r#"(?:^|[\s"'`(])([A-Za-z_][A-Za-z0-9._-]{1,40})[:/]([^\s"'`/@]{5,80})(?:@[\w(\[/]|["'`])"#,
            )?,
            heading: Regex::new(
                r"(?i)^[ \t#*>-]*(?:(?:[\w'/-]+ ){0,3}(?:pass(?:word|wort|phrase|code)s?|mots? de passe|mdp|codes?|credentials?|creds|secrets?|tokens?|identifiants|contrase[nñ]as|acc[eè]s|logins?|access|comptes|accounts)(?: [\w'/-]+){0,3})[ \t*]*(?::|=[ \t]*[\[{(]|:[ \t]*[\[{])?[ \t]*$",
            )?,
            account: Regex::new(concat!(
                r#"(?im)^[ \t]*(?:set (?:system )?login user|username|user|login|local-user|compte|utilisateur|[A-Za-z]+[_-]user(?:name)?)[ \t]+["']?([A-Za-z_][A-Za-z0-9._-]{2,40})["']?(?:;?[ \t]*$|[ \t]+(?:privilege|password|secret|class|authentication|nopassword|role|group|\d)"#,
                r#"|;)"#,
                r#"|(?:\bto|login|user|role)[ \t]+(?:'([A-Za-z0-9._-]{3,40})'@|\[([A-Za-z0-9._\\-]{3,60})\])"#,
                r#"|^([a-z_][A-Za-z0-9._-]{2,31}):[x*!]?:\d+:\d+:"#,
                r#"|\b(?:user|compte|account|utente|benutzer|usuario|utilisateur)(?:name)? (?:is|est|es|è|é|ist|=|:) ?["'`]?([a-z][A-Za-z0-9._-]{3,31})["'`]?(?:[.,;)]|$)"#,
                r#"|\b(?:cn|uid)=([a-z][A-Za-z0-9._-]{3,31}),"#,
            ))?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>, &'static str)) {
        let mut secrets: Vec<Range<usize>> = Vec::new();
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            let words = words(line, at);
            for word in &words {
                if stands_out(word.core) {
                    secrets.push(word.range());
                }
            }
            self.announced(text, line, at, &words, &mut secrets);
            separated_by_space(text, &words, &mut secrets);
            if self.secret_word.is_match(line) {
                for m in self.quoted.captures_iter(line) {
                    if let Some(m) = m.iter().skip(1).flatten().next() {
                        if is_quoted_secret(m.as_str()) {
                            secrets.push(at + m.start()..at + m.end());
                        }
                    }
                }
            }
            for m in self.flag.captures_iter(line) {
                let Some(value) = m.iter().skip(3).flatten().next() else {
                    continue;
                };
                let (program, flag) = (&m[1], &m[2]);
                let other = matches!(
                    program,
                    "mkdir" | "cp" | "pytest" | "install" | "git" | "tar"
                ) || matches!(flag, "k" | "x") && program != "openssl"
                    || value.as_str().contains(['/', ':', '.', '@', '='])
                        && !is_strong_password(value.as_str());
                if !other && looks_like_password(value.as_str()) && !is_reference(value.as_str()) {
                    secrets.push(at + value.start()..at + value.end());
                }
            }
            at += line.len();
            if line.len() <= 60 && self.heading.is_match(line.trim_end()) && !is_status(line) {
                listed(text, line, at, &mut secrets);
            }
        }
        for m in self.pair.captures_iter(text) {
            let value = &m[2];
            // `B2:B120` in a spreadsheet.
            let end = value.split([';', ',', ')']).next().unwrap_or(value);
            if is_cell(&m[1]) && is_cell(end) {
                continue;
            }
            // `sqlx::Pool<Postgres>` is a path.
            if value.starts_with(':') {
                continue;
            }
            if text[..m.get(2).map_or(0, |m| m.start())].ends_with('/') && !m[0].contains('@') {
                continue;
            }
            if kind_of(&m[1]).is_none()
                && is_clean(value)
                && looks_like_password(value)
                && !is_reference(value)
            {
                secrets.extend(m.get(2).map(|value| value.range()));
            }
        }
        for m in self.account.captures_iter(text) {
            if let Some(name) = m.iter().skip(1).flatten().next() {
                // "User guide" is a title, "  User jdupont" an SSH setting.
                let title = m[0].starts_with("User ") && !m[0].contains(['"', '\'']);
                let said = text[..name.start()].ends_with(" is ")
                    || text[..name.start()].ends_with(" est ");
                // "my account is locked"
                let state = said && !is_unknown_account(name.as_str());
                if !title && !state && is_account(name.as_str()) && kind_of(name.as_str()).is_none()
                {
                    found(name.range(), "SYSTEM_USER");
                }
            }
        }
        for range in secrets {
            found(range, "PASSWORD");
        }
    }

    /// Secrets around the words that announce them.
    fn announced(
        &self,
        text: &str,
        line: &str,
        at: usize,
        words: &[Word],
        secrets: &mut Vec<Range<usize>>,
    ) {
        for announcement in self.announcement.find_iter(line) {
            let (start, end) = (at + announcement.start(), at + announcement.end());
            if text[end..].starts_with(['_', '-', '(', '/', '.', '@'])
                && !text[end..].starts_with(". ")
                || text[..start].ends_with(['_', '.', '/', '$'])
                // "passe de Java à Kotlin" is a verb.
                || announcement.as_str().eq_ignore_ascii_case("passe")
                    && [" de ", " à ", " en ", " par "]
                        .iter()
                        .any(|word| text[end..].starts_with(word))
                // "new-password" is a name, "WLAN-Passwort" a German word.
                || text[..start].ends_with('-') && !text[start..].starts_with(char::is_uppercase)
            {
                continue;
            }
            let after = words.partition_point(|word| word.start < end);
            let before = words.partition_point(|word| word.start < start);
            for word in &words[before.saturating_sub(BEFORE)..before] {
                if (is_strong_password(word.core) || is_word_and_number(word.core))
                    && is_clean(word.core)
                    && !is_reference(word.core)
                {
                    secrets.push(word.range());
                }
            }
            let marked = text[end..]
                .trim_start_matches(['"', '\'', ' '])
                .starts_with([':', '=', '?']);
            let mut introduced = marked;
            // "pass it as `prompt`" is a verb, "pass is prompt" is not.
            let verb = ["pass", "passe", "passes"]
                .contains(&announcement.as_str().to_lowercase().as_str())
                && !marked
                && words.get(after).is_none_or(|word| !is_copula(word.raw));
            let mut stated = marked;
            let reach = &words[after..words.len().min(after + AFTER)];
            for (i, word) in reach.iter().enumerate() {
                let core = word.core;
                let plain = word.quoted() && core.chars().count() >= 4 && !core.contains(['_', '/'])
                        // "send the token as `bearer`"
                        && (stated || !is_in_dictionary(&core.to_lowercase()));
                if !is_reference(core)
                    && is_clean(core)
                    && (is_strong_password(core)
                        || is_word_and_number(core)
                        || introduced && (looks_like_password(core) || plain))
                {
                    secrets.push(word.range());
                } else if introduced {
                    if let Some(range) = passphrase(text, word.start) {
                        secrets.push(range);
                        break;
                    }
                    let last = i + 1 == reach.len() || word.raw.ends_with(['.', ',', '!']);
                    if last && is_invented(word) {
                        secrets.push(word.range());
                    }
                }
                // "or", "and" only join values: "X or Y".
                let lower = word.raw.to_lowercase();
                introduced = !verb && CONNECTIVES.contains(&lower.as_str())
                    || word.raw.ends_with([':', '=', '>', '→'])
                    || introduced && i == 0 && word.core.is_empty();
                stated = word.raw.ends_with([':', '=']) || is_copula(&lower);
            }
            // "backup codes:" and the values on the next lines.
            let heading = line.trim_end();
            if heading.ends_with(':') && at + heading.len() <= end + 40 {
                let next = at + line.len();
                for value in text[next..].split_inclusive('\n').take(12) {
                    let trimmed = value.trim().trim_start_matches(['-', '*', '•', '>', ' ']);
                    let offset = trimmed.as_ptr() as usize - text.as_ptr() as usize;
                    let grouped = trimmed.len() >= 8
                        && trimmed
                            .bytes()
                            .all(|b| b.is_ascii_digit() || b == b'-' || b == b' ')
                        && trimmed.bytes().filter(u8::is_ascii_digit).count() >= 6;
                    let single = !trimmed.contains(' ') && looks_like_password(trimmed);
                    if single || grouped {
                        secrets.push(offset..offset + trimmed.len());
                    } else if let Some(range) = passphrase(text, offset) {
                        secrets.push(range);
                        break;
                    } else {
                        break;
                    }
                }
            }
        }
    }
}

/// Values listed under a title such as "passwords:", one per line.
fn listed(text: &str, title: &str, at: usize, secrets: &mut Vec<Range<usize>>) {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let key = title.trim_end().ends_with([':', '[', '{', '(']);
    let mut inside = None;
    for line in text[at..].lines().take(40) {
        let item = line.trim_start_matches([' ', '\t', '-', '*', '•', '>', '"', '\'']);
        let deeper = indent(line) > indent(title) || line.trim_start().starts_with(['-', '*', '•']);
        // Once the items are indented, the first line that is not ends them.
        if item.is_empty() || key && !deeper && *inside.get_or_insert(deeper) {
            return;
        }
        inside.get_or_insert(deeper);
        let start = item.as_ptr() as usize - text.as_ptr() as usize;
        let words = words(item, start);
        let code = |value: &str| {
            (4..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
        };
        for (i, word) in words.iter().enumerate() {
            let core = word.core.trim_end_matches(['"', '\'', ',']);
            // A row of a table, not a password with a comma inside.
            let row = core.contains([',', ';', '|'])
                && core
                    .split([',', ';', '|'])
                    .all(|cell| !is_strong_password(cell));
            let value = !row
                && (is_word_and_number(core)
                    || looks_like_password(core) && !is_identifier_path(core)
                    || looks_generated(core)
                    || code(core) && i > 0 && words[i - 1].raw.ends_with(':'));
            if value && is_clean(core) && !is_reference(core) {
                secrets.push(word.start..word.start + core.len());
            }
        }
        // "passwords:" and then "box: bamboo"
        if let [name, value] = &words[..] {
            let plural = ["passwords", "passphrases", "mots de passe"]
                .iter()
                .any(|name| {
                    title
                        .to_lowercase()
                        .trim_start_matches(['#', ' '])
                        .starts_with(name)
                });
            let plain =
                value.core.chars().count() >= 4 && value.core.chars().all(char::is_alphanumeric);
            if plural && plain && name.raw.ends_with(':') && !is_reference(value.core) {
                secrets.push(value.range());
            }
        }
        if words.len() >= 4 {
            let last = words.iter().position(|word| word.raw.ends_with(':'));
            let first = words.get(last.map_or(0, |i| i + 1));
            secrets.extend(first.and_then(|word| passphrase(text, word.start)));
        }
    }
}

/// `community V RO`, `password 7 V`, `setx BACKUP_KEY V`: a secret's name, then
/// its value, with no punctuation between them.
fn separated_by_space(text: &str, words: &[Word], secrets: &mut Vec<Range<usize>>) {
    for (i, name) in words.iter().enumerate() {
        if name.raw.len() != name.core.len() || name.core.len() > 60 {
            continue;
        }
        // "message-digest-key 1 md5 V", "standby 1 authentication V"
        let known = match name.core {
            "md5" | "authentication" => Some((Kind::Password, true)),
            name => kind_of(name),
        };
        let Some((kind, true)) = known else {
            continue;
        };
        if !kind.is_secret() {
            continue;
        }
        let value = words[i + 1..].iter().take(4).find(|word| {
            let number = word.core.len() <= 2 && word.core.bytes().all(|b| b.is_ascii_digit());
            !number && !FORMATS.contains(&word.core.to_lowercase().as_str())
        });
        let Some(value) = value else { continue };
        let fits = match kind {
            Kind::MaybeSecret => is_strong_password(value.core) || looks_generated(value.core),
            Kind::Pin => value.core.len() >= 4 && value.core.bytes().all(|b| b.is_ascii_digit()),
            _ => looks_like_password(value.core) || looks_generated(value.core),
        };
        if fits && is_clean(value.core) && !is_reference(value.core) {
            secrets.push(value.range());
        } else if value.raw.starts_with(QUOTES) {
            secrets.extend(passphrase(text, value.start));
        }
    }
}

/// Names of accounts written right before a secret: `name:secret`,
/// `name / secret`, `"name", "secret"`, `name%secret`.
pub(crate) fn account_before(text: &str, secret: &Range<usize>) -> Option<Range<usize>> {
    let before = &text[..secret.start];
    let joined = before.trim_end_matches(['"', '\'', '`']);
    let opened = before.len() > joined.len();
    let left = [
        " / ", ", ", " et ", " and ", " y ", " und ", " e ", ":", "/", "%", ",",
    ]
    .iter()
    .find_map(|separator| {
        let left = joined.strip_suffix(separator)?;
        let closed = left.ends_with(['"', '\'', '`']);
        // A list of strings, or a plain pair, but not `key: "value"`.
        (opened == closed || *separator == "%" && opened)
            .then(|| left.trim_end_matches(['"', '\'', '`']))
    })?;
    let start = left
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || "._-".contains(*c))
        .last()?
        .0;
    let name = &left[start..];
    let path =
        left[..start].ends_with(['/', '\\', '$', '.', '{', '<']) && !left[..start].ends_with("//");
    (!path && is_account(name) && kind_of(name).is_none()).then_some(start..left.len())
}

fn is_account(name: &str) -> bool {
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    (3..=40).contains(&name.len())
        && letters >= 3
        && !is_shared_account(name)
        && !is_reference(name)
        && !is_common_word(name)
        && !SENTENCE_WORDS.contains(&name.to_lowercase().as_str())
}

/// A password recognisable alone: both cases, a digit, and a symbol inside
/// that neither code nor prose puts there.
fn stands_out(word: &str) -> bool {
    let core = word.trim_end_matches(['!', '?']);
    let has = |test: fn(&char) -> bool| core.chars().any(|c| test(&c));
    if !(8..=64).contains(&word.len())
        || word.contains([
            '/', '\\', '=', ':', '(', ')', '[', ']', '{', '}', '<', '>', '|', ';', ',', '"', '\'',
            '`',
        ])
        || word.starts_with(['$', '%', '#', '&', '@', '-', '.', '*'])
        || ["a-z", "A-Z", "0-9"]
            .iter()
            .any(|class| word.contains(class))
        || !(has(char::is_ascii_lowercase)
            && has(char::is_ascii_uppercase)
            && has(char::is_ascii_digit))
    {
        return false;
    }
    let symbols: Vec<(usize, char)> = word
        .char_indices()
        .filter(|(i, c)| "!#$%^&*?@".contains(*c) && (*i < core.len() || "$!".contains(*c)))
        .collect();
    let escapes = word.matches('%').count() == symbols.len()
        && word
            .split('%')
            .skip(1)
            .all(|part| part.len() >= 2 && part.bytes().take(2).all(|b| b.is_ascii_hexdigit()));
    match symbols[..] {
        [] => false,
        [(i, symbol)] => {
            let digits = word[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
            match symbol {
                // `Class#method`, `Outer$Inner`, `Width*100` are code.
                '*' | '%' | '&' => digits >= 3 && word[i + 1 + digits..].starts_with(['_', '-']),
                '$' => digits >= 2,
                // `Issue#123`
                '#' => digits >= 2 && i + 1 + digits < word.len(),
                '@' => false,
                _ => i < core.len(),
            }
        }
        _ => !escapes,
    }
}

/// `tulipe1234`: ordinary elsewhere, a password next to the word "password".
pub(crate) fn is_word_and_number(word: &str) -> bool {
    let letters = word.trim_end_matches(|c: char| c.is_ascii_digit());
    letters.len() >= 4
        && word.len() - letters.len() >= 3
        && letters.chars().all(|c| c.is_ascii_alphabetic())
        // "in version2024"
        && !(is_ordinary(letters) && word.len() == letters.len() + 4 && matches!(word.get(letters.len()..letters.len() + 2), Some("19" | "20")))
        && looks_like_password(word)
}

/// A lowercase word of no dictionary, after "the password is".
fn is_invented(word: &Word) -> bool {
    word.core.len() >= 5
        && word.core.chars().all(|c| c.is_ascii_lowercase())
        && !is_ordinary(word.core)
        && !TECHNICAL.contains(&word.core)
        && !SENTENCE_WORDS.contains(&word.core)
}

/// Four words or more that make no sentence, or three joined by hyphens.
pub(crate) fn passphrase(text: &str, start: usize) -> Option<Range<usize>> {
    let rest = text[start..].lines().next()?;
    let end = rest
        .find(|c: char| !(c.is_alphabetic() || c == ' ' || c == '-'))
        .unwrap_or(rest.len());
    let closed = rest[end..]
        .chars()
        .next()
        .is_none_or(|c| "\"'`».,;)(|}".contains(c));
    let phrase = rest[..end].trim_end_matches([' ', '-']);
    let hyphens = phrase.contains('-');
    if hyphens && phrase.contains(' ') || !closed {
        return None;
    }
    let words: Vec<&str> = phrase.split([' ', '-']).collect();
    let plausible = words.len() >= if hyphens { 3 } else { 4 }
        && words.len() <= 24
        && words.iter().all(|word| {
            word.chars().count() >= 3
                && word.chars().all(char::is_lowercase)
                && !SENTENCE_WORDS.contains(word)
        });
    plausible.then(|| start..start + phrase.len())
}

/// Whether a word of a line holds a value alone, and not `name=value`, a call
/// or a piece of JSON. Those notations are parsed elsewhere.
fn is_clean(word: &str) -> bool {
    let name = word
        .find(|c: char| !(c.is_ascii_alphanumeric() || "_.-".contains(c)))
        .unwrap_or(word.len());
    // "What is a token signature?"
    let plain = word
        .trim_end_matches(['!', '?'])
        .chars()
        .all(char::is_alphabetic);
    !(plain && word.ends_with(['!', '?']))
        && !(name > 0 && word[name..].starts_with(['=', '(', '[', '{', '"', '\'', '<']))
        && !["\":", "\",", "=\"", "{\"", "://", "</"]
            .iter()
            .any(|code| word.contains(code))
}

/// "Process exited with code 0" is followed by what the process printed.
fn is_status(line: &str) -> bool {
    const STATES: &[&str] = &[
        "exit", "exited", "exits", "status", "error", "return", "returned", "http", "finished",
        "failed", "denied", "refused", "granted", "erreur", "sortie", "retour", "terminé",
        "refusé", "signal", "response",
    ];
    let line = line.trim_end();
    let number =
        !line.trim_start().starts_with('#') && line.ends_with(|c: char| c.is_ascii_digit());
    number
        || line
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| STATES.contains(&word.to_lowercase().as_str()))
}

/// Words that state what a value is, where the others of [`CONNECTIVES`] can
/// also tell how it is used.
fn is_copula(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "is" | "was"
            | "est"
            | "était"
            | "etait"
            | "c'est"
            | "ist"
            | "lautet"
            | "es"
            | "era"
            | "é"
            | "è"
            | "jest"
            | "är"
            | "er"
            | "="
            | "→"
            | "->"
            | "=>"
            | ":"
            | "now"
            | "devient"
            | "becomes"
            | "becomes:"
    )
}

fn is_cell(name: &str) -> bool {
    let row = name.trim_start_matches(|c: char| c.is_ascii_uppercase());
    (1..=3).contains(&(name.len() - row.len()))
        && !row.is_empty()
        && row.bytes().all(|b| b.is_ascii_digit())
}

fn is_quoted_secret(value: &str) -> bool {
    let code = value.contains([' ', '/', '(', '=', ':', ',', '<', '{'])
        || value.starts_with(['#', '.', '$', '@', '-', '%'])
        || value.contains(['_', '-', '.']) && !is_strong_password(value);
    !code && looks_like_password(value) && !is_reference(value)
}

fn words(line: &str, at: usize) -> Vec<Word<'_>> {
    const OPENING: &[char] = &['"', '\'', '`', '«', '(', '*', ':', '[', '“', '<', '+', '>'];
    const CLOSING: &[char] = &['.', ',', ';', ':', ')', '"', '\'', '`', '»', ']', '”', '>'];
    line.split_whitespace()
        .map(|raw| {
            let core = raw.trim_start_matches(OPENING);
            let mut core = core.trim_end_matches(CLOSING);
            if raw.starts_with('*') {
                core = core.trim_end_matches('*');
            }
            let offset = raw.as_ptr() as usize - line.as_ptr() as usize;
            let opening = raw.len() - raw.trim_start_matches(OPENING).len();
            Word {
                start: at + offset + opening,
                core,
                raw,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::expand;

    fn found(text: &str, entity: &str) -> Vec<String> {
        let mut values = Vec::new();
        Context::new().unwrap().find(text, |range, e| {
            if e == entity && !values.contains(&text[range.clone()].to_owned()) {
                values.push(text[range].to_owned());
            }
        });
        values
    }

    #[test]
    fn secrets_in_sentences_are_found() {
        for (text, value) in [
            ("The admin password is {p14}, please rotate it.", "{p14}"),
            ("Le mot de passe temporaire est {p14}.", "{p14}"),
            ("password is now set to azerty123", "azerty123"),
            ("Voici le code wifi : jqbdmzjo622", "jqbdmzjo622"),
            ("my password for the old server ({p14}) works", "{p14}"),
            ("le mot de passe est \"tulipe\"", "tulipe"),
            ("the token is `{w24}`", "{w24}"),
            ("das Passwort lautet jqbdmzjo622.", "jqbdmzjo622"),
            (
                "the passphrase is harbor falcon mitten cactus",
                "harbor falcon mitten cactus",
            ),
            (
                "phrase secrète : harbor-falcon-mitten",
                "harbor-falcon-mitten",
            ),
            ("backup codes:\n12345-67890", "12345-67890"),
        ] {
            assert_eq!(found(&expand(text), "PASSWORD"), [expand(value)], "{text}");
        }
    }

    #[test]
    fn secrets_after_a_bare_name_are_found() {
        for (text, value) in [
            ("snmp-server community jqbdmzjo622 RO", "jqbdmzjo622"),
            ("neighbor 10.0.0.2 password 7 jqbdmzjo622", "jqbdmzjo622"),
            ("setx BACKUP_KEY {w24} /M", "{w24}"),
            ("redis-cli -h localhost -a jqbdmzjo622 ping", "jqbdmzjo622"),
            ("field.send_keys('jqbdmzjo622')  # password", "jqbdmzjo622"),
        ] {
            assert_eq!(found(&expand(text), "PASSWORD"), [expand(value)], "{text}");
        }
    }

    #[test]
    fn ordinary_lines_are_left_alone() {
        for text in [
            "The password is required and must be at least 12 characters long.",
            "le mot de passe est expiré, merci de le réinitialiser",
            "Le mot de passe doit contenir au moins douze caractères",
            "your token is invalid or has expired",
            "The token is signed with RS256.",
            "password is hashed with bcrypt on server2",
            "the secret is in src/config2/prod.yaml",
            "The password is $PASSWORD",
            "PWD=/srv/app1 ; USER=root",
            "token_type=Bearer&expires_in=3600 for the token",
            "password_hash char(60), phone varchar(20)",
            "Bearer realm=\"api2\", error=\"invalid_token\"",
            "the user is logged out",
            "See Issue#12 and Foo$Bar2, Width*100, Hello%20World2",
            "mkdir -p build2024 && docker run -p 8080:80 nginx",
            "npm install react@18.2.0 actions/checkout@v4",
            "const re = /^[A-Za-z0-9!@#$%^&*]{8,}$/",
        ] {
            assert_eq!(found(text, "PASSWORD"), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn accounts_next_to_secrets_are_found() {
        for (text, secret, account) in [
            ("a://jdupont:S3@h", "S3", "jdupont"),
            ("login('jdupont', 'S3')", "S3", "jdupont"),
            ("jdupont / S3 on staging", "S3", "jdupont"),
            ("-U 'jdupont%S3'", "S3", "jdupont"),
        ] {
            let start = text.find(secret).unwrap();
            let range = account_before(text, &(start..start + secret.len())).unwrap();
            assert_eq!(&text[range], account);
        }
        for (text, secret) in [
            ("password:S3", "S3"),
            ("x: {\"key\":\"S3\"}", "S3"),
            ("root:S3", "S3"),
        ] {
            let start = text.find(secret).unwrap();
            assert_eq!(
                account_before(text, &(start..start + secret.len())),
                None,
                "{text}"
            );
        }
    }

    #[test]
    fn bare_accounts_are_found() {
        for text in [
            "username jdupont privilege 15",
            "Host x\n  User jdupont\n",
            "jdupont:x:1004:1004:x",
            "GRANT ALL TO 'jdupont'@'%'",
        ] {
            assert_eq!(found(text, "SYSTEM_USER"), ["jdupont"], "{text}");
        }
        for text in ["User guide", "login page is down", "username root"] {
            assert_eq!(found(text, "SYSTEM_USER"), Vec::<String>::new(), "{text}");
        }
    }
}
