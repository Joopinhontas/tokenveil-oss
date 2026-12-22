//! Token grammar: the single definition of what counts as a token in a text.
//!
//! `Session::anonymize` and `Session::restore` both use this scanner. That
//! shared definition is what makes the round trip exact: every string the
//! restorer could act on is found, and neutralised, when the text goes out.
//!
//! The canonical form is `<NAME_12>`. Models alter tokens, so the scanner
//! also accepts the alterations seen in practice:
//!
//! - any letter case: `<person_1>`;
//! - escaped delimiters: `&lt;` `&gt;`, `&#60;` `&#62;`, `&#x3c;` `&#x3e;`,
//!   `\u003c` `\u003e`;
//! - Markdown escapes, also doubled by JSON: `\<PERSON\_1\>`, `\\_`;
//! - spaces inside the delimiters: `< PERSON_1 >`.

use crate::EntityType;

const OPENERS: [&[u8]; 5] = [b"<", b"&lt;", b"&#60;", b"&#x3c;", b"\\u003c"];
const CLOSERS: [&[u8]; 5] = [b">", b"&gt;", b"&#62;", b"&#x3e;", b"\\u003e"];
/// A Markdown escape is one backslash, two once JSON has escaped it.
const MAX_BACKSLASHES: usize = 2;
const MAX_PADDING: usize = 3;
/// Name, separator and number, with room for escaped underscores.
const MAX_INNER: usize = 96;
const MAX_NUMBER_DIGITS: usize = 9;

/// A token found in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub start: usize,
    pub end: usize,
    pub entity: EntityType,
    pub number: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum Scan {
    Token(Found),
    /// The text ends inside what may still become a token.
    Prefix,
    No,
}

/// Tokens of `text` from left to right, and the offset from which the end of
/// the text may be the beginning of a token cut by a chunk boundary
/// (`text.len()` when nothing is pending).
pub(crate) fn scan(text: &str) -> (Vec<Found>, usize) {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !matches!(bytes[at], b'<' | b'&' | b'\\') {
            at += 1;
            continue;
        }
        match scan_at(bytes, at) {
            Scan::Token(token) => {
                at = token.end;
                found.push(token);
            }
            Scan::Prefix => return (found, at),
            Scan::No => at += 1,
        }
    }
    (found, bytes.len())
}

/// Canonical spelling, the only one ever written by `Session::anonymize`.
pub(crate) fn canonical(entity: &EntityType, number: u32) -> String {
    format!("<{}_{}>", entity.as_str(), number)
}

fn scan_at(bytes: &[u8], at: usize) -> Scan {
    let mut pending = false;
    for escapes in 0..=MAX_BACKSLASHES {
        if escapes > 0 && bytes.get(at + escapes - 1) != Some(&b'\\') {
            break;
        }
        match body(bytes, at, at + escapes, escapes > 0) {
            Scan::Token(token) => return Scan::Token(token),
            Scan::Prefix => pending = true,
            Scan::No => {}
        }
    }
    if pending {
        Scan::Prefix
    } else {
        Scan::No
    }
}

/// Parses opener, name, number and closer from `from`. A token opened with a
/// Markdown escape (`\<`) must be closed with one (`\>`): the backslash in
/// `C:\<PERSON_1>` belongs to the path, not to the token.
fn body(bytes: &[u8], start: usize, from: usize, escaped_opener: bool) -> Scan {
    let mut at = match literal(bytes, from, &OPENERS) {
        Lit::Full(len) => from + len,
        Lit::Prefix => return Scan::Prefix,
        Lit::No => return Scan::No,
    };
    at += padding(bytes, at);

    let inner_start = at;
    let mut inner = String::new();
    loop {
        match bytes.get(at) {
            None => return prefix_if(inner_is_plausible(&inner)),
            Some(b) if b.is_ascii_alphanumeric() || *b == b'_' => {
                inner.push(b.to_ascii_uppercase() as char);
                at += 1;
            }
            Some(b'\\') => {
                let run = backslashes(bytes, at);
                match bytes.get(at + run) {
                    None => return prefix_if(inner_is_plausible(&inner)),
                    Some(b'_') => {
                        inner.push('_');
                        at += run + 1;
                    }
                    Some(_) => break,
                }
            }
            Some(_) => break,
        }
        if at - inner_start > MAX_INNER {
            return Scan::No;
        }
    }
    let Some((entity, number)) = split_inner(&inner) else {
        return Scan::No;
    };

    at += padding(bytes, at);
    let run = backslashes(bytes, at);
    // `\u003e` starts with a backslash of its own: try it before reading the
    // backslashes as Markdown escapes.
    let (closer, escaped_closer) = match literal(bytes, at, &CLOSERS) {
        Lit::No => (literal(bytes, at + run, &CLOSERS), run > 0),
        direct => (direct, false),
    };
    match closer {
        Lit::Full(len) if escaped_closer || !escaped_opener => Scan::Token(Found {
            start,
            end: at + if escaped_closer { run } else { 0 } + len,
            entity,
            number,
        }),
        Lit::Full(_) | Lit::No => Scan::No,
        Lit::Prefix => Scan::Prefix,
    }
}

fn prefix_if(plausible: bool) -> Scan {
    if plausible {
        Scan::Prefix
    } else {
        Scan::No
    }
}

/// Cheap filter for an unfinished name: enough to stop holding back ordinary
/// text such as `<3` in a stream.
fn inner_is_plausible(inner: &str) -> bool {
    inner.chars().next().is_none_or(|c| c.is_ascii_uppercase())
}

fn split_inner(inner: &str) -> Option<(EntityType, u32)> {
    let (name, digits) = inner.rsplit_once('_')?;
    if digits.is_empty()
        || digits.len() > MAX_NUMBER_DIGITS
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((EntityType::new(name).ok()?, digits.parse().ok()?))
}

fn padding(bytes: &[u8], at: usize) -> usize {
    bytes
        .iter()
        .skip(at)
        .take(MAX_PADDING)
        .take_while(|b| **b == b' ')
        .count()
}

fn backslashes(bytes: &[u8], at: usize) -> usize {
    bytes
        .iter()
        .skip(at)
        .take(MAX_BACKSLASHES)
        .take_while(|b| **b == b'\\')
        .count()
}

enum Lit {
    Full(usize),
    Prefix,
    No,
}

/// Matches one of `options` at `at`, ignoring ASCII case.
fn literal(bytes: &[u8], at: usize, options: &[&[u8]]) -> Lit {
    let rest = bytes.get(at..).unwrap_or_default();
    let mut prefix = false;
    for option in options {
        if rest.len() >= option.len() {
            if rest[..option.len()].eq_ignore_ascii_case(option) {
                return Lit::Full(option.len());
            }
        } else if option[..rest.len()].eq_ignore_ascii_case(rest) {
            prefix = true;
        }
    }
    if prefix {
        Lit::Prefix
    } else {
        Lit::No
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> Vec<(String, String)> {
        scan(text)
            .0
            .into_iter()
            .map(|f| {
                (
                    text[f.start..f.end].to_owned(),
                    canonical(&f.entity, f.number),
                )
            })
            .collect()
    }

    fn one(text: &str) -> Option<String> {
        let found = tokens(text);
        (found.len() == 1 && found[0].0 == text).then(|| found[0].1.clone())
    }

    #[test]
    fn canonical_and_altered_forms_are_recognised() {
        for form in [
            "<PERSON_1>",
            "<person_1>",
            "<Person_1>",
            "< PERSON_1 >",
            "&lt;PERSON_1&gt;",
            "&LT;PERSON_1&GT;",
            "&#60;PERSON_1&#62;",
            "&#x3C;PERSON_1&#x3e;",
            "\\u003cPERSON_1\\u003e",
            "\\u003CPERSON_1\\u003E",
            "<PERSON\\_1>",
            "<PERSON\\\\_1>",
            "\\<PERSON\\_1\\>",
            "\\\\<PERSON\\\\_1\\\\>",
            "<PERSON_1\\>",
            "&lt;PERSON_1>",
        ] {
            assert_eq!(one(form).as_deref(), Some("<PERSON_1>"), "{form}");
        }
        assert_eq!(one("<FR_NIR_12>").as_deref(), Some("<FR_NIR_12>"));
    }

    #[test]
    fn near_misses_are_plain_text() {
        for text in [
            "<PERSON>",
            "<PERSON_>",
            "<PERSON_01>",
            "<PERSON_0>",
            "<_1>",
            "<1_1>",
            "<PERSON_1",
            "PERSON_1>",
            "<PERSON_1_>",
            "<PERSON__>",
            "<PERSON_1234567890>",
            "<PERSON-1>",
            "<PER SON_1>",
            "<    PERSON_1>",
            "<div>",
            "a < b && c > d",
            "<é_1>",
        ] {
            assert!(tokens(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_path_backslash_is_not_part_of_the_token() {
        assert_eq!(
            tokens("C:\\<PERSON_1>"),
            [("<PERSON_1>".to_owned(), "<PERSON_1>".to_owned())]
        );
        assert_eq!(tokens("\\<PERSON_1\\>")[0].0, "\\<PERSON_1\\>");
    }

    #[test]
    fn several_tokens_and_broken_ones() {
        let found = tokens("<A_1><B_2> <C_<D_3>> &lt;E_4&gt;");
        let canon: Vec<&str> = found.iter().map(|f| f.1.as_str()).collect();
        assert_eq!(canon, ["<A_1>", "<B_2>", "<D_3>", "<E_4>"]);
    }

    #[test]
    fn pending_offset_marks_a_possible_cut_token() {
        for (text, held) in [
            ("abc <", 4),
            ("abc <PERS", 4),
            ("abc <PERSON_1", 4),
            ("abc <PERSON_1 ", 4),
            ("abc &l", 4),
            ("abc &", 4),
            ("abc \\", 4),
            ("abc \\u00", 4),
            ("abc <PERSON\\", 4),
            ("abc <PERSON_1\\", 4),
            ("abc <PERSON_1&g", 4),
            ("abc <A_1> <B", 10),
            ("abc <3", 6),
            ("abc < b", 4),
            ("abc < b c", 9),
            ("abc <PERSON_1>", 14),
            ("abc &amp;", 9),
            ("abc \\n", 6),
        ] {
            assert_eq!(scan(text).1, held, "{text}");
        }
    }

    #[test]
    fn pending_part_is_bounded() {
        let long = format!("<{}", "A".repeat(500));
        assert_eq!(scan(&long).1, long.len());
    }
}
