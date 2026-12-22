//! What the description of a program says, and no name nor secret.
//!
//! A coding agent sends the documentation of its tools with each request:
//! "`load(key: string)`: returns the stored value", "approval question for
//! `require_escalated`", "You are powered by Claude Opus 5.5". A word masked
//! there is masked in every command that holds it.

use std::ops::Range;

use crate::lexicon::{is_family, is_given};
use crate::technical::{explain, Piece};
use crate::words::is_in_dictionary;
use crate::Finding;

pub(crate) fn drop(text: &str, findings: &mut Vec<Finding>) {
    findings.retain(|finding| {
        let range = &finding.range;
        let value = &text[range.clone()];
        !match finding.entity {
            "PASSWORD" | "API_SECRET" | "COMMON_PASSWORD" => {
                is_word(value) && goes_on(text, range.end) && after_signature(&text[..range.start])
                    || is_type(value)
            }
            "SYSTEM_USER" | "HOSTNAME" => {
                is_option(value)
                    || matches!(value, "can" | "may" | "must" | "should" | "will" | "could")
                    || value.starts_with(char::is_uppercase)
                        && is_in_dictionary(&value.to_lowercase())
                        && orders(&text[range.end..])
                    || is_constant(&text[..range.start], value)
                    || is_word(value)
                        && goes_on(text, range.end)
                        && (value.starts_with(char::is_uppercase)
                            || after_signature(&text[..range.start]))
                    || text[..range.start].ends_with("context: ")
                        && goes_on(text, range.end)
                        && (is_word(value) || value.ends_with("ing"))
            }
            "PERSON" | "ORGANIZATION" | "LOCATION" => {
                is_product(text, range)
                    || is_option(value)
                    || finding.score < 0.9 && is_tool(text, range)
                    || is_missed(text, range)
            }
            _ => false,
        }
    });
}

/// A word of the dictionary that is nobody's name.
fn is_word(value: &str) -> bool {
    let lower = value.to_lowercase();
    let known = || is_in_dictionary(&lower) || explain(&lower) <= Piece::Word;
    value.len() > 2
        && value.chars().all(char::is_alphabetic)
        && !value.chars().skip(1).any(char::is_uppercase)
        && (OPTIONS.contains(&lower.as_str()) || !is_given(&lower) && !is_family(&lower) && known())
}

/// `Buffer }` of `interface A { token: Buffer }`.
fn is_type(value: &str) -> bool {
    let name = value.trim_end_matches([' ', '}', ';', ',', ')', '[', ']', '|', '?']);
    matches!(
        name,
        "Buffer"
            | "Uint8Array"
            | "ArrayBuffer"
            | "Date"
            | "SecretStr"
            | "SecretString"
            | "CryptoKey"
            | "KeyObject"
            | "Vec<u8>"
            | "&[u8]"
            | "bytes"
    )
}

/// Whether a sentence continues after a word: " the stored value".
fn goes_on(text: &str, end: usize) -> bool {
    text[end..]
        .strip_prefix(' ')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_lowercase() || c == '`'))
}

/// "run_as_user: Run the command", "target_user: Send this message".
fn orders(after: &str) -> bool {
    [
        " the ", " a ", " an ", " this ", " these ", " your ", " one ", " le ", " la ", " les ",
        " un ", " une ",
    ]
    .iter()
    .any(|article| after.starts_with(article))
}

/// "`load(key: string)`: ", "login(user, password) -> Session: ": the colon
/// follows what a call takes, not the word inside it. A value after
/// "Wifi (password): " is one.
fn after_signature(before: &str) -> bool {
    let Some(head) = before.strip_suffix(": ") else {
        return false;
    };
    let line = head.rsplit('\n').next().unwrap_or_default();
    let Some(close) = line.rfind(')') else {
        return false;
    };
    // What it returns: "`", "?: string", " -> Promise<string>"
    let returned = &line[close + 1..];
    let typed = returned.len() <= 60
        && (returned.trim_matches(['`', '*', ' ']).is_empty()
            || returned.trim_start().starts_with(['-', '=', ':']));
    let mut depth = 0;
    let open = line[..=close].char_indices().rev().find_map(|(at, c)| {
        match c {
            ')' => depth += 1,
            '(' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(at)
    });
    typed
        && open.is_some_and(|at| {
            line[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || "_>".contains(c))
        })
}

/// What the names of options and of the constants of an interface are made of.
#[rustfmt::skip]
const OPTIONS: &[&str] = &[
    "require", "required", "requires", "use", "default", "allow", "allowed", "deny", "denied", "ask", "read", "write", "only", "with", "without", "full",
    "access", "permission", "permissions", "policy", "mode", "max", "min", "count", "size", "length", "limit", "timeout", "type", "status", "enabled",
    "disabled", "enable", "disable", "always", "never", "auto", "manual", "retry", "request", "response", "input", "output", "invocable", "callable",
    "danger", "optional", "schema", "format", "failure", "success", "approval", "option", "options", "params", "args", "argument", "arguments", "result", "results",
];

/// `require_escalated`, `--max-findings`, `findings.length`: only words that
/// everybody has, and one that programs use for their settings.
fn is_option(value: &str) -> bool {
    let parts: Vec<String> = value
        .split(['_', '-', '.'])
        .map(str::to_lowercase)
        .collect();
    let cased = value.chars().all(|c| !c.is_uppercase()) || !value.contains(char::is_lowercase);
    let options = parts
        .iter()
        .filter(|part| OPTIONS.contains(&part.as_str()))
        .count();
    parts.len() > 1
        && cased
        && options > 0
        && parts.iter().all(|part| {
            OPTIONS.contains(&part.as_str())
                || part.len() > 1
                    && part.bytes().all(|b| b.is_ascii_lowercase())
                    && (is_in_dictionary(part) || explain(part) <= Piece::Word)
                    && !is_given(part)
                    // `danger_full_access`
                    && (options > 1 || !is_family(part))
        })
}

/// `schema: FINDINGS_SCHEMA`: the variable called after the field it fills.
fn is_constant(before: &str, value: &str) -> bool {
    let key = before
        .trim_end()
        .trim_end_matches([':', '='])
        .rsplit(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or_default();
    let last = value.rsplit_once('_').map(|(_, last)| last);
    key.len() > 2
        && !value.contains(char::is_lowercase)
        && last.is_some_and(|last| last.eq_ignore_ascii_case(key))
}

/// What comes after the name of a family of models.
#[rustfmt::skip]
const PRODUCTS: &[&str] = &[
    "opus", "sonnet", "haiku", "fable", "code", "platform", "desktop", "agent", "sdk", "api", "console", "cli", "pro", "max", "team", "enterprise", "instant",
    "flash", "ultra", "studio", "advanced", "plus", "mini", "turbo", "nano", "models", "apps", "app", "web", "mobile", "cowork", "sol", "terra", "luna", "astra",
];

/// "Claude Opus", "Opus" of "Opus 5.5", `gpt-6.3-astra`. "Claude Martin" is
/// somebody.
fn is_product(text: &str, range: &Range<usize>) -> bool {
    let value = text[range.clone()].to_lowercase();
    let mut words = value.split(' ');
    let first = words.next().unwrap_or_default();
    let family = |word: &str| {
        matches!(
            word,
            "claude" | "gpt" | "chatgpt" | "codex" | "gemini" | "mistral" | "grok" | "copilot"
        )
    };
    let number = |text: &str| {
        text.strip_prefix([' ', '-'])
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    let mut rest = words.peekable();
    if rest.peek().is_some() {
        return family(first)
            && rest.all(|word| {
                PRODUCTS.contains(&word) || word.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            });
    }
    let before = &text[..range.start];
    let version = before
        .rsplit(|c: char| !(c.is_ascii_alphanumeric() || "-.".contains(c)))
        .next()
        .unwrap_or_default()
        .to_lowercase();
    // `gpt-6.3-` before `astra`
    let numbered = version
        .split_once('-')
        .and_then(|(name, rest)| Some((name, rest.strip_suffix('-')?)))
        .is_some_and(|(name, rest)| {
            family(name) && rest.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        });
    matches!(first, "opus" | "sonnet" | "haiku" | "fable") && number(&text[range.end..])
        || numbered && (PRODUCTS.contains(&first) || is_in_dictionary(first))
}

/// "(Tools: Read, Edit)", "the dedicated Read, Edit, or Write tools".
fn is_tool(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    let lower = value.to_lowercase();
    if value.contains(' ') || !value.starts_with(char::is_uppercase) || !is_in_dictionary(&lower) {
        return false;
    }
    let listed = |c: char| c.is_alphanumeric() || ", `*_".contains(c);
    let before = text[..range.start].trim_end_matches(listed);
    let words: Vec<&str> = text[range.end..]
        .split(|c: char| !listed(c))
        .next()
        .unwrap_or_default()
        .split([' ', ',', '`'])
        .filter(|word| !word.is_empty() && !matches!(*word, "or" | "and"))
        .collect();
    let end = words
        .iter()
        .position(|word| matches!(*word, "tool" | "tools"));
    ["Tools:", "tools:", "Tool:"]
        .iter()
        .any(|key| before.ends_with(key))
        || end.is_some_and(|end| {
            words[..end]
                .iter()
                .all(|word| word.starts_with(char::is_uppercase))
        })
}

/// "one cache miss buys a longer wait": no Miss Buys.
fn is_missed(text: &str, range: &Range<usize>) -> bool {
    let value = &text[range.clone()];
    !value.contains(char::is_uppercase)
        && ["cache miss ", "a miss ", "near miss ", "each miss "]
            .iter()
            .any(|end| text[..range.start].ends_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(text: &str, value: &str, entity: &'static str) -> bool {
        let start = text.find(value).unwrap();
        let range = start..start + value.len();
        let mut findings = vec![Finding {
            range,
            entity,
            score: 0.4,
        }];
        drop(text, &mut findings);
        !findings.is_empty()
    }

    #[test]
    fn the_description_of_a_function_holds_no_secret() {
        for (text, value) in [
            ("`load(key: string)`: returns the stored value", "returns"),
            ("- `login(user, password)`: connects the client", "connects"),
            ("sign(token: str) -> bytes: signs a message", "signs"),
            ("get(secret: string): Promise<string>: reads it", "reads"),
        ] {
            assert!(!kept(text, value, "PASSWORD"), "{text}");
        }
        for (text, value) in [
            ("password: returns", "returns"),
            ("Wifi (password): sunshine for all", "sunshine"),
            ("password (prod): sunshine for now", "sunshine"),
            ("password: orange to open it", "orange"),
            ("deploy(token): Winter2024 is the one", "Winter2024"),
            ("unlock(key: string): k9XvP2mQ is it", "k9XvP2mQ"),
        ] {
            assert!(kept(text, value, "PASSWORD"), "{text}");
        }
    }

    #[test]
    fn options_and_constants_are_no_accounts() {
        for (text, value) in [
            ("question for `require_escalated`", "require_escalated"),
            ("user: read_only", "read_only"),
            ("Pass --max-findings", "max-findings"),
            ("schema: FINDINGS_SCHEMA", "FINDINGS_SCHEMA"),
            ("message_user: Ask the user", "Ask"),
            ("run_as_user: Run the command", "Run"),
            ("account with `danger_full_access`", "danger_full_access"),
            ("The user can pass `--verbose`", "can"),
            ("clear context: testing engagements", "testing"),
        ] {
            assert!(!kept(text, value, "SYSTEM_USER"), "{text}");
        }
        for (text, value) in [
            ("user: svc_paie", "svc_paie"),
            ("user: marie_read", "marie_read"),
            ("account COMPTA_PROD", "COMPTA_PROD"),
            ("schema: TALBOT_PROD", "TALBOT_PROD"),
            ("host: circuit-breaker", "circuit-breaker"),
            ("login: fibrelia_access", "fibrelia_access"),
            ("user: orange is locked", "orange"),
            ("context: lagoon", "lagoon"),
            ("user: marie_read_only", "marie_read_only"),
            ("user: Orange", "Orange"),
        ] {
            assert!(kept(text, value, "SYSTEM_USER"), "{text}");
        }
    }

    #[test]
    fn a_model_is_nobody() {
        for (text, value) in [
            ("Co-Authored-By: Claude Opus 5.5 <x>", "Claude Opus"),
            ("the model named Opus 5.5", "Opus"),
            ("their Claude Platform account", "Claude Platform"),
            ("\"gpt-6.3-astra\"", "astra"),
            ("(Tools: Read, Edit)", "Edit"),
            ("the dedicated Read, Edit, or Write tools", "Read"),
            ("one cache miss buys a longer wait", "buys"),
        ] {
            assert!(!kept(text, value, "PERSON"), "{text}");
        }
        for (text, value) in [
            ("Claude Martin called", "Claude Martin"),
            ("Claude called", "Claude"),
            ("Opus Dupont", "Opus Dupont"),
            ("Read, the tools are late", "Read"),
            ("gpt-4-brionnex", "brionnex"),
            ("Miss Buys", "Buys"),
        ] {
            assert!(kept(text, value, "PERSON"), "{text}");
        }
    }
}
