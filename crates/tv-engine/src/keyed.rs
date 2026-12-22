//! Values announced by a field name, in any notation: environment files, YAML,
//! JSON, TOML, INI, HCL, XML, query strings, connection strings, command
//! flags, source code, forms and logs.
//!
//! A regular expression cannot tell where such a value ends, and a password
//! cut at its first special character is a leak, so the value is parsed
//! according to the notation around it.

use std::ops::Range;

use crate::pattern::Regex;

use crate::keys::{accepts, is_common_word, kind_of, words, Kind};
use crate::plausible::{is_reference, is_strong_password, looks_like_password};
use crate::words::{is_in_dictionary, is_ordinary};

/// Longest value read for a field.
const MAX_VALUE: usize = 8192;

/// Dates, for fields that announce a date of birth.
pub(crate) const DATE: &str = concat!(
    r"(?:\d{4}[-/. ]\d{1,2}[-/. ]\d{1,2}|\d{1,2}[-/. ]\d{1,2}[-/. ]\d{2,4}|(?:19|20)\d{6}|\d{4}(?:19|20)\d{2}",
    r"|\d{1,2}(?:er|st|nd|rd|th)?(?: of)?[ -]\p{L}{3,9}\.?,?[ -]\d{4}|\p{L}{3,9}\.? \d{1,2}(?:st|nd|rd|th)?,? \d{4})",
);

pub(crate) struct Keyed {
    date: Regex,
    pair_name: Regex,
}

struct Field<'t> {
    name: &'t str,
    start: usize,
    kind: Kind,
    certain: bool,
    /// The name is a run of words, as in a form or a sentence.
    phrase: bool,
}

impl Keyed {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        Ok(Self {
            date: Regex::new(&format!("^{DATE}"))?,
            pair_name: Regex::new(
                r#"(?i)(?:^|[\s,{<"'(])(?:\w*key|\w*name|nom|variable|env|option)["']?(?:\s*[=:]\s*|\s+)["']?([\w.:/-]+)"#,
            )?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>, Kind)) {
        let bytes = text.as_bytes();
        for (at, &byte) in bytes.iter().enumerate() {
            let next = bytes.get(at + 1).copied().unwrap_or(b'\n');
            let previous = at.checked_sub(1).map_or(b'\n', |i| bytes[i]);
            match byte {
                b'=' => {
                    if b"=!<>+-*/%|&^~".contains(&previous) && !(previous == b'!' && next != b'=') {
                        continue;
                    }
                    let comparison = previous == b'!' || next == b'=';
                    let end = match next {
                        b'=' if bytes.get(at + 2) == Some(&b'=') => at + 3,
                        b'=' | b'>' => at + 2,
                        b'~' => continue,
                        _ => at + 1,
                    };
                    let Some(field) = self.field_before(text, at) else {
                        continue;
                    };
                    let value = text[end..].trim_start_matches([' ', '\t']);
                    if !comparison || value.starts_with(['"', '\'']) {
                        self.value(text, &field, end, b'=', &mut found);
                    }
                }
                b':' => {
                    if matches!(next, b':' | b'=')
                        || previous == b':'
                        || next == b'/' && bytes.get(at + 2) == Some(&b'/')
                    {
                        continue;
                    }
                    if let Some(field) = self
                        .field_before(text, at)
                        .filter(|_| !is_annotation(&text[at + 1..]))
                    {
                        self.value(text, &field, at + 1, b':', &mut found);
                    }
                }
                b'>' => element(text, at, &mut found),
                b'-' if next == b'-' && !previous.is_ascii_alphanumeric() && previous != b'-' => {
                    flag(text, at, &mut found);
                }
                b'(' if matches!(next, b'"' | b'\'') => setter(text, at, &mut found),
                b',' if matches!(previous, b'"' | b'\'') => argument(text, at, &mut found),
                _ => {}
            }
        }
    }

    fn field_before<'t>(&self, text: &'t str, at: usize) -> Option<Field<'t>> {
        let line = line_before(text, at);
        let trimmed = line.trim_end_matches([' ', '\t', '?', '!', ':', '*']);
        let quote = trimmed.chars().next_back().filter(|c| "\"'`]".contains(*c));
        let (name, phrase) = match quote {
            Some(quote) => {
                let inner = trimmed.trim_end_matches(['"', '\'', '`', ']', '\\']);
                let open = if quote == ']' { '[' } else { quote };
                let start = inner.rfind(open).map_or(0, |i| i + open.len_utf8());
                (inner[start..].trim_start_matches(['"', '\'', '`']), None)
            }
            None => {
                let name = trailing(trimmed, |c| c.is_alphanumeric() || "_-.".contains(c));
                let phrase = trailing(trimmed, |c| c.is_alphanumeric() || "_-.' ()°".contains(c));
                (name, Some(phrase.trim_start_matches([' ', '-', '.'])))
            }
        };
        let field = |name: &'t str, is_phrase: bool| {
            let (kind, certain) = kind_of(name)?;
            Some(Field {
                name,
                start: name.as_ptr() as usize - text.as_ptr() as usize,
                kind,
                certain,
                phrase: is_phrase,
            })
        };
        if name.len() > 100 {
            return None;
        }
        let long = phrase.filter(|phrase| phrase.len() > name.len() && phrase.len() <= 100);
        long.and_then(|phrase| field(phrase, true))
            .filter(|field| field.certain)
            .or_else(|| field(name, false))
            .or_else(|| {
                self.pair(text, line, name)
                    .and_then(|name| field(name, false))
            })
            .or_else(|| annotated(line).and_then(|name| field(name, false)))
    }

    /// The other half of `name: DB_PASSWORD` + `value: ...`.
    fn pair<'t>(&self, text: &'t str, line: &'t str, name: &str) -> Option<&'t str> {
        let words = words(name);
        if !matches!(
            words.rsplit(' ').next(),
            Some("value" | "valeur" | "content" | "default")
        ) {
            return None;
        }
        let end = line.as_ptr() as usize - text.as_ptr() as usize + line.len() - name.len();
        let mut start = end.saturating_sub(200);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        let names = self.pair_name.captures_iter(text.get(start..end)?);
        names.last()?.get(1).map(|m| m.as_str())
    }

    fn value(
        &self,
        text: &str,
        field: &Field,
        after: usize,
        separator: u8,
        found: &mut impl FnMut(Range<usize>, Kind),
    ) {
        let rest = &text[after..];
        // The working directory.
        if matches!(field.name, "PWD" | "OLDPWD") && rest.starts_with('/') {
            return;
        }
        let line = rest.lines().next().unwrap_or_default();
        let trimmed = line.trim_start_matches([' ', '\t']);
        let trimmed = trimmed
            .strip_prefix("** ")
            .or(trimmed.strip_prefix("* "))
            .unwrap_or(trimmed);
        let start = after + line.len() - trimmed.len();
        let offset = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
        let mut accept = |part: &str, quoted: bool| {
            if accepts(field.kind, field.certain, part, quoted) {
                found(offset(part)..offset(part) + part.len(), field.kind);
                return true;
            }
            false
        };
        if let Some(literal) = quoted(&text[start..]) {
            accept(literal, true);
            return;
        }
        if field.kind.is_secret() {
            if trimmed.starts_with('[') {
                let end = text[start..].find(']').unwrap_or(0).min(MAX_VALUE);
                for item in literals(&text[start..start + end]) {
                    accept(item, true);
                }
                return;
            }
            let header = trimmed.trim_end();
            let block = header.strip_prefix(['|', '>']).is_some_and(|indicator| {
                indicator
                    .chars()
                    .all(|c| c.is_ascii_digit() || "+-".contains(c))
            });
            if header.is_empty() || block && separator == b':' {
                for part in following_lines(text, field.start, start + trimmed.len(), block) {
                    let part = quoted(part).unwrap_or(part);
                    if block || looks_like_password(part) {
                        accept(part, false);
                    }
                }
                return;
            }
        }
        let Some(candidate) = self.unquoted(text, field, start, separator) else {
            return;
        };
        // "`user`: who is asking" defines a field.
        if field.kind == Kind::User && is_in_dictionary(candidate) {
            let after = offset(candidate) + candidate.len();
            let next = text[after..].lines().next().unwrap_or_default();
            let next = next.trim_start_matches([' ', ',']);
            let next = until(next, |c, _| !c.is_alphanumeric());
            if next.len() > 1
                && is_ordinary(next)
                && kind_of(next).is_none()
                && !matches!(next, "and" | "et" | "with" | "avec" | "mdp" | "pass")
            {
                return;
            }
        }
        // "PASS: the build is green" is the result of a check.
        if field.name.eq_ignore_ascii_case("pass")
            && separator == b':'
            && (!looks_like_password(candidate) || candidate.starts_with('/'))
            && (candidate.contains(' ') || candidate.contains('/') || field.name == "PASS")
        {
            return;
        }
        let code = field.kind.is_secret()
            || matches!(
                field.kind,
                Kind::User | Kind::Person | Kind::City | Kind::Organization
            );
        if code && is_expression(text, field, candidate, start) {
            if field.kind.is_secret() {
                // SecretStr("..."), String::from("..."), getenv("X", "...")
                literals(trimmed)
                    .filter(|literal| is_strong_password(literal) && !literal.contains('_'))
                    .for_each(|literal| {
                        accept(literal, true);
                    });
            }
            return;
        }
        accept(candidate, false);
    }

    /// Where a value without quotes ends.
    fn unquoted<'t>(
        &self,
        text: &'t str,
        field: &Field,
        start: usize,
        separator: u8,
    ) -> Option<&'t str> {
        let before = line_before(text, field.start);
        let mut line = text[start..].lines().next()?;
        if let Some(quote) = open_quote(line_before(text, start)) {
            line = until(line, |_, rest| rest.starts_with(quote));
        }
        line = until(line, |_, rest| {
            rest.starts_with("</")
                || rest.starts_with("<br")
                || rest.starts_with("\\n")
                || rest.starts_with("\\r")
        });
        let previous = before.trim_end_matches(' ').chars().next_back();
        if matches!(previous, Some('?' | '&')) {
            return Some(until(line, |c, _| {
                c == '&' || c == '#' || c.is_whitespace()
            }));
        }
        let pairs = |rest: &str| {
            rest.strip_prefix(';').is_some_and(|rest| {
                let name = rest.trim_start();
                name.is_empty()
                    || name
                        .find('=')
                        .is_some_and(|i| i < 40 && !name[..i].contains([';', '"']))
            })
        };
        if previous == Some(';') || line.char_indices().any(|(i, _)| pairs(&line[i..])) {
            return Some(
                until(line, |_, rest| {
                    pairs(rest) || previous == Some(';') && rest.starts_with(';')
                })
                .trim_end(),
            );
        }
        match field.kind {
            Kind::BirthDate => self.date.find(line).map(|m| m.as_str()),
            Kind::Phone => {
                let number = until(line, |c, _| !(c.is_ascii_digit() || " +-.()/".contains(c)));
                Some(number.trim_end_matches(|c: char| !c.is_ascii_digit()))
            }
            Kind::NationalId
            | Kind::CompanyId
            | Kind::Account
            | Kind::Card
            | Kind::Plate
            | Kind::Pin
            | Kind::CardCode => Some(reference_number(line)),
            Kind::Person | Kind::City | Kind::Organization | Kind::Address => {
                let part = until(line, |c, rest| {
                    "|;\t()<>{}\"".contains(c)
                        || rest.starts_with("  ")
                        || rest.starts_with(" - ")
                        || rest.starts_with(" / ")
                        || c == ',' && field.kind != Kind::Address
                });
                Some(before_next_field(part).trim_end_matches([' ', '.', ',']))
            }
            Kind::User | Kind::Email | Kind::Host | Kind::CustomerRef | Kind::RowNumber => {
                let word = until(line, |c, _| {
                    c.is_whitespace() || ",;()[]{}<>|\"'".contains(c)
                });
                Some(word.trim_end_matches(['.', ':']))
            }
            Kind::Password | Kind::Secret | Kind::MaybeSecret => {
                secret_extent(line, before, field, separator)
            }
        }
    }
}

/// End of an unquoted secret. A lone word is taken whole, symbols included.
/// Several plain words are a passphrase only when they fill the line of a
/// configuration file.
fn secret_extent<'t>(line: &'t str, before: &str, field: &Field, separator: u8) -> Option<&'t str> {
    let line = until(line, |_, rest| {
        rest.starts_with(" #") || rest.starts_with(" //")
    });
    let next_pair = |rest: &str| {
        rest.strip_prefix(',').is_some_and(|rest| {
            let name = trailing_start(rest);
            !name.is_empty() && rest[name.len()..].starts_with(['=', ':'])
        })
    };
    let word = until(line, |c, rest| c.is_whitespace() || next_pair(rest));
    let mut word = word.trim_end_matches([',', ';']);
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
        if word.ends_with(close) && !word.contains(open) {
            word = word.trim_end_matches(close);
        }
    }
    let starts_line = before.split_whitespace().all(|w| {
        matches!(
            w,
            "export" | "set" | "ENV" | "ARG" | "-" | "+" | "#" | "//" | ";" | ">" | "*"
        )
    });
    let whole = line.trim().trim_end_matches([',', ';']);
    if starts_line && !field.phrase && whole.len() > word.len() && !looks_like_password(word) {
        let command = separator == b'=' && whole.contains(" -");
        if !command && !is_common_word(word) && !whole.contains(['=', ':']) {
            return Some(whole);
        }
    }
    if field.phrase {
        word = word
            .trim_end_matches(['.', '!', '?'])
            .trim_end_matches(['"', '\'', '*', '`']);
        let sentence = words(field.name).split(' ').count() >= 4;
        if sentence && !looks_like_password(word) {
            return None;
        }
    }
    Some(word)
}

/// `password: str = ...`, `let token: &str = ...`: the name before the type.
fn annotated(line: &str) -> Option<&str> {
    let (head, kind) = line.rsplit_once(':')?;
    let is_type = kind.len() < 40
        && kind
            .chars()
            .all(|c| c.is_alphanumeric() || " _[]<>&.|?'".contains(c));
    let head = head.trim_end_matches(['?', '!', ' ']);
    is_type.then(|| trailing(head, |c| c.is_alphanumeric() || c == '_'))
}

/// Whether what follows `name:` is a type: `string): Promise`, `&str = "..."`.
fn is_annotation(after: &str) -> bool {
    let after = after.trim_start_matches(' ');
    let name = until(after, |c, _| {
        !(c.is_ascii_alphanumeric() || "_&<>[]|. ".contains(c))
    });
    let end = &after[name.len()..];
    let first = name
        .trim_start_matches('&')
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or_default();
    end.starts_with('=')
        && !end.starts_with("==")
        && name.ends_with(' ')
        && first.len() > 1
        && !first.contains(|c: char| c.is_ascii_digit())
        || end.starts_with([')', ',']) && is_reference(first)
}

/// `<password>...</password>` and `<property name="password">...</property>`.
fn element(text: &str, at: usize, found: &mut impl FnMut(Range<usize>, Kind)) {
    let line = line_before(text, at);
    let Some(open) = line.rfind('<') else {
        return;
    };
    let tag = &line[open + 1..];
    if tag.starts_with(['/', '?', '!']) || tag.ends_with('/') || tag.len() > 300 {
        return;
    }
    let mut attributes = tag.split([' ', '\t']);
    let element = attributes.next().unwrap_or_default();
    let element = element.rsplit(':').next().unwrap_or(element);
    let named = attributes.find_map(|attribute| {
        let (name, value) = attribute.split_once('=')?;
        matches!(name, "name" | "key" | "Name" | "Key").then(|| value.trim_matches(['"', '\'']))
    });
    let Some((kind, certain)) = kind_of(element).or_else(|| kind_of(named?)) else {
        return;
    };
    let content = until(&text[at + 1..], |c, _| c == '<');
    let (content, start) = match text[at + 1..].strip_prefix("<![CDATA[") {
        Some(data) => (until(data, |_, rest| rest.starts_with("]]>")), at + 10),
        None => (content, at + 1),
    };
    let value = content.trim();
    let start = start + content.len() - content.trim_start().len();
    let closed = text[start + value.len()..]
        .trim_start()
        .starts_with(['<', ']']);
    if closed && value.len() <= MAX_VALUE && accepts(kind, certain, value, true) {
        found(start..start + value.len(), kind);
    }
}

/// `--password value`. The form with `=` is an ordinary pair.
fn flag(text: &str, at: usize, found: &mut impl FnMut(Range<usize>, Kind)) {
    let name = trailing_start(&text[at..]);
    let after = at + name.len();
    let Some(rest) = text[after..].strip_prefix(' ') else {
        return;
    };
    let Some((kind, certain)) = kind_of(name) else {
        return;
    };
    let rest = rest.trim_start_matches(' ');
    let value = match quoted(rest) {
        Some(value) => value,
        None => until(rest, |c, _| c.is_whitespace() || "\"'|;&`".contains(c)),
    };
    if value.starts_with('-') || value.is_empty() || !(kind.is_secret() || kind == Kind::User) {
        return;
    }
    let start = value.as_ptr() as usize - text.as_ptr() as usize;
    if accepts(kind, certain, value, false) {
        found(start..start + value.len(), kind);
    }
}

/// `setPassword("...")`, `withToken("...")`.
fn setter(text: &str, at: usize, found: &mut impl FnMut(Range<usize>, Kind)) {
    const READS: &[&str] = &[
        "get", "read", "fetch", "validate", "check", "is", "has", "find", "load", "lookup",
        "resolve", "parse", "hash", "require", "remove", "delete", "test", "expect", "assert",
        "log", "print", "verify", "from", "generate",
    ];
    let name = trailing(line_before(text, at), |c| c.is_alphanumeric() || c == '_');
    let Some((kind, true)) = kind_of(name) else {
        return;
    };
    let words = words(name);
    let verb = words.split(' ').next().unwrap_or_default();
    let Some(value) = quoted(&text[at + 1..]) else {
        return;
    };
    if kind.is_secret()
        && !READS.contains(&verb)
        && kind_of(value).is_none()
        && accepts(kind, true, value, true)
    {
        found(at + 2..at + 2 + value.len(), kind);
    }
}

/// `define('DB_PASSWORD', '...')`, `["--token", "..."]`.
fn argument(text: &str, at: usize, found: &mut impl FnMut(Range<usize>, Kind)) {
    let line = line_before(text, at);
    let inner = &line[..line.len() - 1];
    let Some(open) = inner.rfind(['"', '\'']) else {
        return;
    };
    let Some((kind, certain)) = kind_of(&inner[open + 1..]).filter(|(kind, _)| kind.is_secret())
    else {
        return;
    };
    let rest = text[at + 1..].trim_start_matches([' ', '\t']);
    let Some(value) = quoted(rest) else {
        return;
    };
    let call = inner[..open].ends_with('(') && {
        let function = trailing(&inner[..open - 1], |c| c.is_alphanumeric() || c == '_');
        let function = words(function);
        let verb = function.split(' ').next().unwrap_or_default();
        matches!(
            verb,
            "set"
                | "define"
                | "put"
                | "add"
                | "append"
                | "with"
                | "header"
                | "export"
                | "setenv"
                | "putenv"
        )
    };
    let start = value.as_ptr() as usize - text.as_ptr() as usize;
    if (call || looks_like_password(value))
        && kind_of(value).is_none()
        && accepts(kind, certain, value, true)
    {
        found(start..start + value.len(), kind);
    }
}

/// Whether an unquoted value is code: a variable, a call, an attribute.
fn is_expression(text: &str, field: &Field, value: &str, start: usize) -> bool {
    let rest = text[start..].lines().next().unwrap_or_default();
    let name = trailing_start(rest);
    let called =
        rest[name.len()..].starts_with(['(', '[']) && !name.is_empty() && !is_strong_password(name);
    if called && rest.contains([')', ']']) {
        return true;
    }
    let identifier = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_$?!".contains(c))
    };
    let path: Vec<&str> = value
        .split(['.', ':', '>', '-'])
        .filter(|p| !p.is_empty())
        .collect();
    if is_strong_password(value) || path.is_empty() || !path.iter().all(|part| identifier(part)) {
        return false;
    }
    let camel = value.chars().next().is_some_and(char::is_lowercase)
        && value.contains(|c: char| c.is_ascii_uppercase());
    if matches!(kind_of(value), Some((_, true)))
        || camel && field.kind != Kind::Person && !field.kind.is_secret()
    {
        return true;
    }
    if field.kind.is_secret() && path.len() > 1 && !looks_like_password(value) {
        return true;
    }
    in_code(text, field.start, start)
}

/// Whether the line of a field, or a neighbour, is written in a programming
/// language.
fn in_code(text: &str, from: usize, to: usize) -> bool {
    const KEYWORDS: &[&str] = &[
        "let",
        "const",
        "var",
        "val",
        "def",
        "function",
        "func",
        "fn",
        "if",
        "elif",
        "return",
        "private",
        "public",
        "protected",
        "static",
        "final",
        "import",
        "from",
        "class",
        "struct",
        "interface",
        "async",
        "await",
        "for",
        "while",
        "type",
        "impl",
        "use",
        "package",
    ];
    let mut start = line_before(text, from).len();
    start = from - start;
    for _ in 0..2 {
        start -= line_before(text, start.saturating_sub(1)).len() + usize::from(start > 0);
    }
    let tail = text[to..]
        .split_inclusive('\n')
        .take(3)
        .map(str::len)
        .sum::<usize>();
    text[start..to + tail].lines().take(6).any(|line| {
        let line = line.trim();
        let first = line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        let terminated = line.ends_with([';', '{', '('])
            || line.ends_with("):")
            || line.ends_with("),")
            || line.ends_with(')');
        terminated && line.len() > 1
            || KEYWORDS.contains(&first) && line.contains(' ') && !line.contains(" : ")
            || line.starts_with("self.")
            || line.starts_with("this.")
            || line.starts_with('@') && !line.contains(' ')
    })
}

/// Content of the literal `text` starts with, quotes and prefix excluded.
fn quoted(text: &str) -> Option<&str> {
    let prefix = text
        .bytes()
        .take(3)
        .take_while(|b| b"rbfuRBFUL@&\\$".contains(b))
        .count();
    let body = &text[prefix..];
    let quote = body.chars().next().filter(|c| "\"'`".contains(*c))?;
    let bytes = body.as_bytes();
    let triple = bytes.len() > 5 && bytes[1] == bytes[0] && bytes[2] == bytes[0];
    if triple {
        let end = body[3..].find(&body[..3])?;
        return Some(body[3..3 + end].trim()).filter(|v| v.len() <= MAX_VALUE);
    }
    let escaped_quote = prefix > 0 && text[..prefix].ends_with('\\');
    let mut at = 1;
    while at < bytes.len().min(MAX_VALUE) {
        match bytes[at] {
            b'\\' if escaped_quote && bytes.get(at + 1) == Some(&(quote as u8)) => {
                return Some(&body[1..at])
            }
            b'\\' => at += 1,
            b'\n' if quote != '`' => return body.get(1..at),
            b if b == quote as u8 => {
                // SQL and YAML double a quote to keep it in the value.
                if bytes.get(at + 1) == Some(&b) && quote == '\'' {
                    at += 1;
                } else {
                    return Some(&body[1..at]);
                }
            }
            _ => {}
        }
        at += 1;
    }
    body.get(1..)
        .filter(|rest| rest.len() < MAX_VALUE && !rest.is_empty())
}

/// Every literal between quotes in `text`.
fn literals(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let open = rest.find(['"', '\''])?;
        let literal = quoted(&rest[open..])?;
        rest = rest.get(open + literal.len() + 2..).unwrap_or_default();
        Some(literal)
    })
}

/// Lines that carry the value of a field whose own line has none: a YAML
/// block, a list, or a value pushed to the next line.
fn following_lines(text: &str, field: usize, after: usize, block: bool) -> Vec<&str> {
    let before = line_before(text, field);
    let indent = before.len() - before.trim_start_matches(' ').len();
    let lines = text[after..].lines().skip(1).take(60);
    let mut parts = Vec::new();
    for line in lines {
        let value = line.trim();
        let deeper = line.len() - line.trim_start().len() > indent;
        if value.is_empty() && !block {
            continue;
        }
        if block {
            if !deeper {
                break;
            }
            parts.push(value);
        } else if let Some(item) = value.strip_prefix("- ") {
            parts.push(item.trim());
        } else {
            if parts.is_empty() && !value.contains(char::is_whitespace) {
                parts.push(value);
            }
            break;
        }
    }
    parts
}

/// Digits and capitals of a number written in groups, at the start of `line`.
fn reference_number(line: &str) -> &str {
    let mut end = 0;
    for (at, group) in groups(line) {
        let digits = group.bytes().any(|b| b.is_ascii_digit());
        let capitals = group.bytes().all(|b| b.is_ascii_uppercase());
        if !(digits || capitals) || at + group.len() > 45 {
            break;
        }
        end = at + group.len();
    }
    line[..end].trim_end_matches(['.', ',', '-', '/'])
}

fn groups(line: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = &line[at..];
        let start = at + rest.len() - rest.trim_start_matches(' ').len();
        let group = until(&line[start..], |c, _| {
            !(c.is_ascii_alphanumeric() || ".-/".contains(c))
        });
        at = start + group.len();
        (!group.is_empty()).then_some((start, group))
    })
}

/// Cuts "Dupont Prénom : Jean" before the next field name.
fn before_next_field(part: &str) -> &str {
    match part.find([':', '=']) {
        Some(at) => {
            let head = part[..at].trim_end();
            head.rfind(' ').map_or("", |space| &head[..space])
        }
        None => part,
    }
}

/// The quote character still open at the end of `line`.
fn open_quote(line: &str) -> Option<char> {
    let mut open = None;
    let mut previous = ' ';
    for c in line.chars() {
        let apostrophe = c == '\'' && previous.is_alphanumeric() && open != Some('\'');
        if matches!(c, '"' | '\'' | '`') && previous != '\\' && !apostrophe {
            match open {
                None => open = Some(c),
                Some(quote) if quote == c => open = None,
                Some(_) => {}
            }
        }
        previous = c;
    }
    open
}

/// The part of the line of `at` that precedes it, at most 1 KB.
fn line_before(text: &str, at: usize) -> &str {
    let mut start = at.saturating_sub(1024);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let start =
        memchr::memrchr(b'\n', &text.as_bytes()[start..at]).map_or(start, |i| start + i + 1);
    &text[start..at]
}

/// Longest prefix of `text` before `stop` is true for a character and what
/// starts at it.
fn until(text: &str, stop: impl Fn(char, &str) -> bool) -> &str {
    let end = text
        .char_indices()
        .find(|(i, c)| stop(*c, &text[*i..]))
        .map_or(text.len(), |(i, _)| i);
    &text[..end]
}

/// Longest suffix of `text` made of accepted characters.
fn trailing(text: &str, accept: impl Fn(char) -> bool) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| accept(*c))
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

/// The identifier `text` starts with.
fn trailing_start(text: &str) -> &str {
    until(text, |c, _| !(c.is_alphanumeric() || "_-.$:".contains(c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::expand;

    fn values(text: &str) -> Vec<String> {
        let mut values = Vec::new();
        Keyed::new()
            .unwrap()
            .find(text, |range, _| values.push(text[range].to_owned()));
        values.dedup();
        values
    }

    #[track_caller]
    fn finds(text: &str, expected: &[&str]) {
        let expected: Vec<String> = expected.iter().map(|v| expand(v)).collect();
        assert_eq!(values(&expand(text)), expected, "{text}");
    }

    #[test]
    fn environment_files() {
        finds("DB_PASSWORD={p14}\nPORT=80", &["{p14}"]);
        finds("export API_TOKEN='{p14}'", &["{p14}"]);
        finds("SECRET=ab;{p6}#x", &["ab;{p6}#x"]);
        finds("PGPASSWORD={w12} psql -h db", &["{w12}"]);
        finds(
            "PASSPHRASE=correct horse battery staple",
            &["correct horse battery staple"],
        );
    }

    #[test]
    fn yaml() {
        finds("db:\n  password: {p14}\n  pool: 10", &["{p14}"]);
        finds("password: {p14} # change me", &["{p14}"]);
        finds("smtp_password: |\n  {p14}\nport: 587", &["{p14}"]);
        finds(
            "- name: DB_PASSWORD\n  value: {p14}\n- name: LOG\n  value: debug",
            &["{p14}"],
        );
        finds("api_keys:\n  - {w20}\n  - {w22}\nx: y", &["{w20}", "{w22}"]);
        finds("password:\n{p14}", &["{p14}"]);
        finds("root_password: 'it''s {p6}'", &["it''s {p6}"]);
    }

    #[test]
    fn json_and_code() {
        finds(r#"{"password": "a\"b{p6}", "port": 1}"#, &[r#"a\"b{p6}"#]);
        finds(r#"{\"password\":\"{p10}\"}"#, &["{p10}"]);
        finds(r#"const apiKey = "{w30}";"#, &["{w30}"]);
        finds(r#"let token: &str = "{w30}";"#, &["{w30}"]);
        finds("'password' => '{p14}',", &["{p14}"]);
        finds(r#"builder.setPassword("{p14}");"#, &["{p14}"]);
        finds("define('DB_PASSWORD', '{p14}');", &["{p14}"]);
        finds(r#"if password == "{p14}":"#, &["{p14}"]);
        finds("connect(host='h', password='{p14}')", &["{p14}"]);
        finds("password = SecretStr(\"{p14}\")", &["{p14}"]);
    }

    #[test]
    fn markup_and_properties() {
        finds(
            "<user>svc-backup</user><password>{p14}</password>",
            &["svc-backup", "{p14}"],
        );
        finds(
            r#"<property name="connection.password">{p14}</property>"#,
            &["{p14}"],
        );
        finds(r#"<add key="SmtpPassword" value="{p14}" />"#, &["{p14}"]);
        finds("spring.datasource.password={p14}\nx=y", &["{p14}"]);
        finds("| Password: {p14} |", &["{p14}"]);
    }

    #[test]
    fn connection_and_query_strings() {
        finds(
            "Server=h;User ID=sa;Password={p14};Encrypt=true",
            &["{p14}"],
        );
        finds(r#""Server=h;Password={w12}""#, &["{w12}"]);
        finds(
            "AccountName=demo;AccountKey={w40}==;EndpointSuffix=x",
            &["{w40}=="],
        );
        finds("GET /cb?access_token={w20}&state=1 HTTP/1.1", &["{w20}"]);
    }

    #[test]
    fn command_flags() {
        finds("tool --password {p14} --verbose", &["{p14}"]);
        finds("tool --token={w20} run", &["{w20}"]);
        finds(r#"["tool", "--token", "{w20}"]"#, &["{w20}"]);
    }

    #[test]
    fn people_and_identifiers() {
        finds(
            "Nom : Guérin | Prénom : Marie-Laure | Service : RH",
            &["Guérin", "Marie-Laure"],
        );
        finds("Nom : Guérin Prénom : Zoé", &["Guérin", "Zoé"]);
        finds(
            r#"{"customerName": "Clémence Yıldız", "phone": "987208804"}"#,
            &["Clémence Yıldız", "987208804"],
        );
        finds("Date de naissance : 22/08/1962", &["22/08/1962"]);
        finds("DOB: April 16, 1957 in London", &["April 16, 1957"]);
        finds("login=jdupont ip=x", &["jdupont"]);
        finds("numéro de compte : 1234 5678 901 ok", &["1234 5678 901"]);
        finds(
            "Adresse : 12 rue des Lilas, Paris",
            &["12 rue des Lilas, Paris"],
        );
    }

    #[test]
    fn code_and_references_are_left_alone() {
        for text in [
            "password = get_password_from_vault(settings)",
            "const { password, token } = req.body;",
            "DB_PASSWORD=${DB_PASSWORD}",
            "password: str = Field(min_length=12)",
            "password: {{ vault_db_password }}",
            "password=$1; token=\"$TOKEN\"",
            "secretKeyRef: {name: db-credentials, key: password}",
            "token = request.headers.get('Authorization')",
            "max_tokens=4096, temperature=0.2",
            "user: node\ntoken_type: bearer\npassword_min_length: 12",
            "function login(user: string, password: string): Promise<void> {",
            "this.password = password;",
            "const token = authToken;",
            "api_key=os.environ[\"OPENAI_API_KEY\"]",
            "password: process.env.DB_PASSWORD,",
            "if (token == null) {",
            "let user = currentUser;",
            "user = request.user\nreturn user",
            "\"password\": \"Enter your password\"",
            "'password' => 'required|min:8',",
            "<input type=\"password\" name=\"password\">",
            "I forgot my password: can you help me?",
            "secrets: inherit",
            "token: ********",
            "for key, value in pairs:",
            "key: value",
            "[\"password\", \"status\", \"email\"]",
            "return jwt.verify(token, \"utf8\")",
            "self.assertEqual(user.name, \"x\")",
        ] {
            assert_eq!(values(text), Vec::<String>::new(), "{text}");
        }
    }
}
