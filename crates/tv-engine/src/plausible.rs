//! What a secret looks like, and what only stands in for one.

/// Character classes present in a value.
struct Classes {
    lower: bool,
    upper: bool,
    digit: bool,
    symbol: bool,
}

impl Classes {
    fn of(value: &str) -> Self {
        Self {
            lower: value.contains(char::is_lowercase),
            upper: value.contains(char::is_uppercase),
            digit: value.contains(|c: char| c.is_numeric()),
            symbol: value.contains(is_password_symbol),
        }
    }

    fn letter(&self) -> bool {
        self.lower || self.upper
    }
}

/// Symbols people put in passwords and that words, paths and code identifiers
/// do not contain.
fn is_password_symbol(c: char) -> bool {
    "!@#$%^&*?+=~|<>§£€µ¤{}[]".contains(c)
}

/// Technical words made of letters and digits that follow "password" or
/// "token" in ordinary sentences.
pub(crate) const TECHNICAL: &[&str] = &[
    "sha1", "sha256", "sha512", "md5", "bcrypt", "argon2", "base64", "utf8", "utf-8", "oauth2",
    "oauth1", "ipv4", "ipv6", "http2", "web3", "win32", "x509", "s3", "ec2", "k8s", "rs256",
    "hs256", "es256", "aes256", "rsa2048", "ed25519", "pbkdf2", "totp", "2fa", "mfa", "p12",
    "oidc",
];

/// Whether a value mixes character kinds like a password chosen by someone,
/// rather than a word, a path, a date or a version.
pub(crate) fn looks_like_password(value: &str) -> bool {
    let length = value.chars().count();
    let kinds = Classes::of(value);
    if !(4..=200).contains(&length) || is_ordinary_notation(value) || is_expression(value) {
        return false;
    }
    let lower = value.to_lowercase();
    if TECHNICAL.contains(&lower.trim_matches(|c: char| !c.is_alphanumeric())) {
        return false;
    }
    (kinds.letter() && kinds.digit && length >= 5)
        || (kinds.symbol && kinds.letter() && length >= 6)
        || (kinds.symbol && kinds.digit && length >= 6)
}

/// A regular expression: `^\d{3}-\d{2}$`.
fn is_expression(value: &str) -> bool {
    [
        r"\d{", r"\d+", r"\w+", r"\w{", "[0-9]", "[a-z", "[A-Z", "(?:", ".*)",
    ]
    .iter()
    .any(|part| value.contains(part))
}

/// A password that stands out without any help from the sentence.
pub(crate) fn is_strong_password(value: &str) -> bool {
    let kinds = Classes::of(value);
    looks_like_password(value)
        && value.chars().count() >= 8
        && kinds.digit
        && kinds.letter()
        && (kinds.symbol || kinds.lower && kinds.upper)
        && !is_identifier_path(value)
}

/// Words with numbers, joined by hyphens: `lune7-onion1-verre1`, `otter-19`.
pub(crate) fn is_numbered_phrase(value: &str) -> bool {
    let words: Vec<&str> = value.split('-').collect();
    let long = words
        .iter()
        .filter(|word| word.trim_end_matches(|c: char| c.is_ascii_digit()).len() >= 4);
    words.len() >= 2
        && long.count() >= 2
        && value.contains(|c: char| c.is_ascii_digit())
        && words.iter().all(|word| {
            !word.is_empty() && word.chars().all(|c| c.is_lowercase() || c.is_ascii_digit())
        })
}

/// Whether a value was produced by a machine: long, without pronounceable
/// segments. `deploy-account-2024` is not.
pub(crate) fn looks_generated(value: &str) -> bool {
    if value.len() < 16 || value.len() > 4096 || is_uuid(value) {
        return false;
    }
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|segment| {
            let changes = segment
                .as_bytes()
                .windows(2)
                .filter(|w| kind(w[0]) != kind(w[1]))
                .count();
            !is_word(segment)
                && (segment.len() >= 10
                    && changes * 5 >= segment.len()
                    && Classes::of(segment).digit
                    || segment.len() >= 20 && changes * 3 >= segment.len())
        })
}

fn kind(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => 0,
        b'A'..=b'Z' => 1,
        _ => 2,
    }
}

/// URLs, paths, e-mails, dates, versions and sizes.
fn is_ordinary_notation(value: &str) -> bool {
    let numeric = |c: char| c.is_ascii_digit() || ".,:/-+%".contains(c);
    let version = value.trim_start_matches(['v', 'V', '~', '^', '=', '>', '<']);
    value.contains("://")
        || value.starts_with(['/', '~', '.', '\\', '-'])
        || value.contains("()")
        || version.chars().all(numeric)
        || is_uuid(value)
        // "ssh deploy@10.24.8.31"
        || value
            .rsplit_once('@')
            .is_some_and(|(_, host)| host.parse::<std::net::Ipv4Addr>().is_ok())
        || value.starts_with('<') && value.ends_with('>')
        || value.split_once('@').is_some_and(|(name, domain)| {
            !name.is_empty()
                && !Classes::of(name).symbol
                && domain.split('.').count() > 1
                && domain
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || ".-".contains(c))
        })
}

/// `config.auth.password`, `module::name`, `some_function_name`.
pub(crate) fn is_identifier_path(value: &str) -> bool {
    let segments = value.split(['.', ':', '_', '-', '/']);
    !value.contains(is_password_symbol) && segments.filter(|s| !s.is_empty()).all(is_word)
}

/// `42`, `user2`, `getUserById`.
fn is_word(segment: &str) -> bool {
    let letters = segment.trim_end_matches(|c: char| c.is_ascii_digit());
    letters.chars().all(|c| c.is_ascii_alphabetic()) && (letters.len() <= 3 || humps(letters))
}

/// Whether letters read as camelCase words.
fn humps(letters: &str) -> bool {
    let bytes = letters.as_bytes();
    let starts = bytes
        .windows(2)
        .filter(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase())
        .count();
    let vowels = letters
        .bytes()
        .filter(|b| b"aeiouyAEIOUY".contains(b))
        .count();
    // Words have vowels, and a hump every three letters at most.
    starts * 3 <= letters.len() && vowels * 5 >= letters.len()
}

pub(crate) fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Words written where a secret would be, to say that there is none here.
const STAND_INS: &[&str] = &[
    "null",
    "nil",
    "none",
    "undefined",
    "true",
    "false",
    "yes",
    "no",
    "redacted",
    "masked",
    "hidden",
    "required",
    "optional",
    "invalid",
    "missing",
    "empty",
    "unset",
    "string",
    "str",
    "bytes",
    "int",
    "integer",
    "number",
    "bool",
    "boolean",
    "text",
    "varchar",
    "char",
    "any",
    "unknown",
    "object",
    "secretstr",
    "default",
    "todo",
    "tbd",
    "n/a",
    "na",
    "unavailable",
    "password",
    "token",
    "secret",
    "bearer",
    "basic",
];

/// Whether a value points at a secret kept elsewhere, or stands for none:
/// variables, templates, placeholders, type names.
///
/// Leaving these in clear is what makes source code and configuration usable
/// by the model, and they reveal nothing.
pub(crate) fn is_reference(value: &str) -> bool {
    let value = value.trim();
    let Some(first) = value.chars().next() else {
        return true;
    };
    let name = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.-:".contains(c))
    };
    let wrapped = |open: &str, close: &str| {
        value.strip_prefix(open).is_some_and(|rest| {
            rest.find(close)
                .is_some_and(|at| at + close.len() == rest.len())
        })
    };
    let variable = value.strip_prefix('$').is_some_and(|rest| {
        rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && (rest.len() <= 2 || !rest.contains(|c: char| c.is_ascii_digit()) && one_case(rest))
    });
    // `${NAME:?message}`
    let message = value
        .strip_prefix('?')
        .is_some_and(|rest| rest.chars().all(|c| c.is_alphabetic() || c == ' '));
    // `<name>[,<name>...]`
    let mut left = value;
    let mut slots = 0;
    let slotted = loop {
        let Some((before, rest)) = left.split_once('<') else {
            break slots > 0 && !left.contains(char::is_alphanumeric);
        };
        let Some((slot, rest)) = rest.split_once('>') else {
            break false;
        };
        let named = slot.starts_with(char::is_alphabetic)
            && slot
                .chars()
                .all(|c| c.is_alphanumeric() || " _-|.".contains(c));
        if !named || before.contains(char::is_alphanumeric) {
            break false;
        }
        slots += 1;
        left = rest;
    };
    // `!apiKey`
    let negated = value.strip_prefix('!').is_some_and(|rest| {
        rest.starts_with(|c: char| c.is_ascii_lowercase())
            && rest
                .chars()
                .all(|c| c.is_ascii_alphabetic() || "._".contains(c))
            && (rest.contains(['.', '_']) || !one_case(rest))
    });
    let repeated = value.chars().all(|c| c == first) && "*xX.•#-?_".contains(first);
    variable
        || message
        || repeated
        || slotted
        // ` name=` between two attributes, `HTTP/1.1`
        || value
            .strip_suffix('=')
            .is_some_and(|name| name.bytes().all(|b| b.is_ascii_lowercase()))
        || value.starts_with("HTTP/") && value.len() <= 8
        || negated
        || wrapped("${", "}")
        || wrapped("$(", ")")
        || wrapped("{{", "}}")
        || wrapped("<", ">")
        || wrapped("[", "]") && name(&value[1..value.len() - 1])
        || wrapped("{", "}") && name(&value[1..value.len() - 1])
        || wrapped("%", "%") && name(&value[1..value.len() - 1])
        || matches!(
            value,
            "%s" | "%v" | "%d" | "%q" | "?" | "{}" | "\"\"" | "''"
        )
        || value.starts_with("${{")
        || value
            .strip_prefix(':')
            .is_some_and(|v| name(v) && one_case(v))
        || STAND_INS.contains(&value.to_lowercase().as_str())
}

fn one_case(value: &str) -> bool {
    let kinds = Classes::of(value);
    !(kinds.lower && kinds.upper)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::expand;

    #[test]
    fn passwords_and_ordinary_words_are_told_apart() {
        for value in [
            "azerty123",
            "hunter2",
            "S3cret!",
            "{p14}",
            "{w20}",
            "a@b!c123",
            "jqbdmzjo622",
        ] {
            assert!(looks_like_password(&expand(value)), "{value}");
        }
        for value in [
            "required",
            "expiré",
            "bcrypt",
            "sha256",
            "2024-06-01",
            "v1.2.3",
            "/etc/app2/key",
            "https://x.io/a1",
            "12",
            "aujourd'hui",
            "a@example.com",
            "min-length",
        ] {
            assert!(!looks_like_password(value), "{value}");
        }
    }

    #[test]
    fn expressions_are_not_passwords() {
        assert!(!looks_like_password(r"^\d{3}\.\d{3}-\d{2}$"));
        assert!(!looks_like_password("[a-z0-9]{8,12}$"));
    }

    #[test]
    fn strong_passwords_are_not_code() {
        for value in ["{p14}", "{w20}", "Summer2024!"] {
            assert!(is_strong_password(&expand(value)), "{value}");
        }
        for value in [
            "server2",
            "getUserById2",
            "AppConfig.v2",
            "azerty123",
            "PasswordField1",
        ] {
            assert!(!is_strong_password(value), "{value}");
        }
    }

    #[test]
    fn generated_values_have_no_words() {
        for value in ["{w24}", "{h32}", "{w12}_{w20}"] {
            assert!(looks_generated(&expand(value)), "{value}");
        }
        for value in [
            "deployment-account-2024",
            "AbstractAuthenticationProcessingFilter",
            "test_user_can_login_2",
            "9fcaa9e5-95bc-4769-84af-186ab14c0c2c",
        ] {
            assert!(!looks_generated(value), "{value}");
        }
    }

    #[test]
    fn references_are_not_secrets() {
        for value in [
            "",
            "$1",
            "$TOKEN",
            "${DB_PASSWORD}",
            "${{ secrets.X }}",
            "{{ vault_password }}",
            "<your-token>",
            "%DB_PASS%",
            "%s",
            "********",
            "xxxx",
            "null",
            "String",
            "$(cat /run/secret)",
            ":password",
            "{password}",
            "[REDACTED]",
        ] {
            assert!(is_reference(value), "{value}");
        }
        for value in [
            "$ecr3t!", "xX9", "changeme", "{abc!12", "<a>b<c>", "${x}abc",
        ] {
            assert!(!is_reference(value), "{value}");
        }
    }
}
