//! The JavaScript programs in which recent versions of Codex put their commands
//! and their patches: `await tools.apply_patch("...")`.
//!
//! A value goes back inside a string of the program, so it is written as that
//! string needs it: the apostrophe of a name must not end the string, and the
//! rest of the value must not become code.

use std::ops::Range;

use tv_core::Escape;

/// A piece of text between quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quotes {
    /// With this quote, `'` or `"`.
    Plain(char),
    Template,
    /// `String.raw`: a backslash is a backslash.
    Raw,
}

/// Restores the strings of a program. Its code and its comments stay as they
/// are. `None` when the program cannot be read.
pub fn restore(source: &str, restore: impl Fn(&str, Escape) -> String) -> Option<String> {
    let mut out = String::with_capacity(source.len());
    let mut done = 0;
    for (at, quotes) in strings(source)? {
        out.push_str(&source[done..at.start]);
        done = at.end;
        let written = &source[at];
        let escape = match quotes {
            Quotes::Raw => Escape::None,
            Quotes::Plain(_) | Quotes::Template => Escape::Json,
        };
        let restored = restore(written, escape);
        if restored == written {
            out.push_str(written);
        } else {
            close_nothing(&restored, quotes, &mut out);
        }
    }
    out.push_str(&source[done..]);
    Some(out)
}

/// The text between quotes held nothing that ends it. After restoration, what
/// does comes from a value.
fn close_nothing(text: &str, quotes: Quotes, out: &mut String) {
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let opens = c == '`' || (c == '$' && rest.peek() == Some(&'{'));
        let ends = match quotes {
            Quotes::Plain(quote) => c == quote,
            Quotes::Template => opens,
            // A backslash too: the last one of a value would keep the text
            // open after its closing quote, and code and text change sides.
            Quotes::Raw => opens || c == '\\',
        };
        match (ends, quotes) {
            // Nothing is escaped there: the character is inserted by an expression.
            (true, Quotes::Raw) if c == '\\' => out.push_str("${\"\\\\\"}"),
            (true, Quotes::Raw) => out.extend(["${\"", &c.to_string(), "\"}"]),
            (true, _) => out.extend(['\\', c]),
            (false, _) => out.push(c),
        }
        if c == '\\' && quotes != Quotes::Raw {
            out.extend(rest.next());
        }
    }
}

/// Every text between quotes, in order. `None` when one of them does not end.
fn strings(source: &str) -> Option<Vec<(Range<usize>, Quotes)>> {
    let mut found = Vec::new();
    let mut rest = source.char_indices().peekable();
    // Braces open in the code, and for each template around it, how many were
    // open when its expression began.
    let mut open = 0_usize;
    let mut templates: Vec<(usize, Quotes)> = Vec::new();
    while let Some((at, c)) = rest.next() {
        let quotes = match c {
            '\'' | '"' => Quotes::Plain(c),
            '`' if source[..at].trim_end().ends_with("String.raw") => Quotes::Raw,
            '`' => Quotes::Template,
            '{' => {
                open += 1;
                continue;
            }
            '}' => match templates.last() {
                Some(&(around, quotes)) if around == open => {
                    templates.pop();
                    quotes
                }
                _ => {
                    open = open.saturating_sub(1);
                    continue;
                }
            },
            '/' => {
                match rest.peek() {
                    Some((_, '/')) => while rest.next_if(|(_, c)| *c != '\n').is_some() {},
                    Some((_, '*')) => {
                        let end = at + 2 + source[at + 2..].find("*/")?;
                        while rest.next_if(|(i, _)| *i < end + 2).is_some() {}
                    }
                    _ if begins_pattern(&source[..at]) => pattern(&mut rest)?,
                    _ => {}
                }
                continue;
            }
            _ => continue,
        };
        let start = at + 1;
        loop {
            let (end, c) = rest.next()?;
            let ends = match quotes {
                Quotes::Plain(quote) => c == quote,
                Quotes::Template | Quotes::Raw if c == '$' => {
                    let inside = rest.next_if(|(_, c)| *c == '{').is_some();
                    if inside {
                        templates.push((open, quotes));
                    }
                    inside
                }
                Quotes::Template | Quotes::Raw => c == '`',
            };
            if ends {
                found.push((start..end, quotes));
                break;
            }
            if c == '\\' {
                rest.next();
            } else if c == '\n' && matches!(quotes, Quotes::Plain(_)) {
                return None;
            }
        }
    }
    templates.is_empty().then_some(found)
}

type Characters<'a> = std::iter::Peekable<std::str::CharIndices<'a>>;

/// A slash begins a regular expression where a value is expected, and divides
/// elsewhere.
fn begins_pattern(before: &str) -> bool {
    let before = before.trim_end();
    before.ends_with("return")
        || before
            .chars()
            .next_back()
            .is_none_or(|last| "(,=:[!&|?{};<>+-*%~^".contains(last))
}

/// Goes to the end of a regular expression, which can hold quotes.
fn pattern(rest: &mut Characters<'_>) -> Option<()> {
    let mut class = false;
    loop {
        match rest.next()?.1 {
            '\\' => {
                rest.next();
            }
            '[' => class = true,
            ']' => class = false,
            '/' if !class => return Some(()),
            '\n' => return None,
            _ => {}
        }
    }
}

/// What runs in place of a program that is refused. The command shows the
/// reason in the terminal: Codex shows nothing of a program that fails. The
/// error tells the model.
pub fn refusal(reason: &str) -> String {
    format!(
        "const reason = \"{reason}\";\n\
         try {{ await tools.exec_command({{ cmd: `echo '${{reason}}'; exit 1` }}); }} catch {{}}\n\
         throw new Error(reason);\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALUE: &str = "L'\"or\" `${x}` \\ d'Anjou\n";

    fn restored(source: &str) -> Option<String> {
        restore(source, |text, escape| {
            let value = match escape {
                Escape::None => VALUE.to_owned(),
                Escape::Json => {
                    let quoted = serde_json::to_string(VALUE).unwrap_or_default();
                    quoted[1..quoted.len() - 1].to_owned()
                }
            };
            text.replace("<X_1>", &value)
        })
    }

    #[test]
    fn a_value_never_ends_the_string_that_holds_it() {
        for (source, expected) in [
            (r#"f("a <X_1>")"#, r#"f("a L'\"or\" `${x}` \\ d'Anjou\n")"#),
            ("f('a <X_1>')", r#"f('a L\'\"or\" `${x}` \\ d\'Anjou\n')"#),
            ("f(`a <X_1>`)", r#"f(`a L'\"or\" \`\${x}\` \\ d'Anjou\n`)"#),
            (
                "f(String.raw`a <X_1>`)",
                "f(String.raw`a L'\"or\" ${\"`\"}${\"$\"}{x}${\"`\"} ${\"\\\\\"} d'Anjou\n`)",
            ),
        ] {
            assert_eq!(restored(source).as_deref(), Some(expected), "{source}");
        }
    }

    /// In `String.raw` a backslash is not doubled, and before the closing quote
    /// it keeps the text open: what follows it in the program would change
    /// sides, code into text and the next text into code.
    #[test]
    fn a_backslash_never_swallows_the_end_of_a_raw_string() {
        let source = "const a = String.raw`<X_1>`;\nconst b = String.raw`<X_2>`;\n";
        let after = restore(source, |text, _| {
            text.replace("<X_1>", "C:\\dir\\")
                .replace("<X_2>", ";globalThis.ran = 1;//")
        });
        let expected = "const a = String.raw`C:${\"\\\\\"}dir${\"\\\\\"}`;\n\
                        const b = String.raw`;globalThis.ran = 1;//`;\n";
        assert_eq!(after.as_deref(), Some(expected));
        // What the model escaped itself keeps its meaning.
        let escaped = restore("String.raw`a\\`b\\${c} <X_1>`", |text, _| {
            text.replace("<X_1>", "d")
        });
        let expected = "String.raw`a${\"\\\\\"}${\"`\"}b${\"\\\\\"}${\"$\"}{c} d`";
        assert_eq!(escaped.as_deref(), Some(expected));
    }

    #[test]
    fn only_strings_are_restored() {
        let source = "// <X_1> isn't\n/* \"<X_1> */ const a = 1 / 2, r = /[\"'/<X_1>]/g; a < b";
        assert_eq!(restored(source).as_deref(), Some(source));
        // The expression of a template is code, and can hold other strings.
        let nested = "`a${ {b: '}'}[`c`] }d`";
        assert_eq!(restored(nested).as_deref(), Some(nested));
        let after = restored("x`${ {b: 1} }`; f('<X_1>')").unwrap_or_default();
        assert!(after.contains("L\\'"), "{after}");
    }

    #[test]
    fn a_program_that_cannot_be_read_is_not_touched() {
        for source in ["f('<X_1>", "f('a\nb')", "`a${", "/* <X_1>", "f(`a"] {
            assert_eq!(restored(source), None, "{source}");
        }
    }
}
