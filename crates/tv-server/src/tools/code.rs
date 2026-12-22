//! Code that the model asks to run. It runs in the browser of the user who
//! asked the question, never here: this server only shows the call, waits for
//! the page, and masks what it reports.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value};
use tv_core::Session;

use super::File;
use crate::api::shares::readable;

/// Longest program, in bytes.
pub const LONGEST: usize = 60_000;
/// Longest output that a page may report, in characters.
pub const OUTPUT: usize = 60_000;
pub const FILES: usize = 20;
const FILE_NAME: usize = 200;
/// Time left to a page to take the call.
pub const TAKEN_WITHIN: Duration = Duration::from_secs(30);
/// A page that says nothing for this long is gone. Browsers let a hidden page
/// speak once a minute.
pub const SILENCE: Duration = Duration::from_secs(75);
/// Longest call, consent included.
pub const LONGEST_CALL: Duration = Duration::from_secs(15 * 60);

/// What the page of the user says about a call.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Report {
    /// Still there, the user has not answered yet.
    Waiting,
    Running,
    /// The user lets what was shown leave.
    Allowed,
    Done {
        #[serde(default)]
        output: String,
        /// The program ended with this error.
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        files: Vec<File>,
    },
    /// The user does not want to run it.
    Refused,
    /// The user stopped the program.
    Stopped,
    Failed {
        reason: Reason,
    },
    /// The page is closing.
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    Timeout,
    Memory,
    /// Python could not start in this browser.
    Load,
}

impl Reason {
    pub fn code(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Memory => "memory",
            Self::Load => "load",
        }
    }
}

/// What the model reads when a call gave nothing.
pub fn explained(error: &str) -> &'static str {
    match error {
        "refused" => "The user does not want to run this program. Answer without it.",
        "stopped" => "The user stopped the program. Answer with what you know.",
        "timeout" => "The program took too long and was stopped.",
        "memory" => "The program used too much memory and was stopped.",
        "load" => "Python cannot start in the browser of the user. Answer without it.",
        "disguised" => {
            "The output was withheld: it holds a protected value that is encoded, reversed or \
             spelled out. Print values as they are, and only those you need."
        }
        _ => "The page of the user was closed before the program ended. Answer without it.",
    }
}

/// Text of a report, with nothing but what a person could read.
pub fn tidy(output: String, error: Option<String>) -> String {
    let error = error.filter(|error| !error.trim().is_empty());
    let mut text = match (output.trim().is_empty(), error) {
        (false, None) => output,
        (false, Some(error)) => format!("{}\n{error}", output.trim_end()),
        (true, Some(error)) => error,
        (true, None) => "(nothing was printed)".to_owned(),
    };
    text.retain(|c| c == '\n' || c == '\t' || !c.is_control());
    cut(text, OUTPUT)
}

/// The beginning of a text that is too long, which says so.
pub fn cut(text: String, longest: usize) -> String {
    match text.char_indices().nth(longest) {
        Some((end, _)) => format!("{}\n(cut here, the rest is too long)", &text[..end]),
        None => text,
    }
}

pub fn tidy_files(files: Vec<File>) -> Vec<File> {
    let files = files.into_iter().take(FILES).map(|file| File {
        name: file
            .name
            .chars()
            // "\u{202e}fdp.exe" reads "exe.pdf" on a screen.
            .filter(|c| !c.is_control() && !unseen(*c))
            .take(FILE_NAME)
            .collect(),
        size: file.size,
    });
    files.filter(|file| !file.name.is_empty()).collect()
}

/// A character that a page does not show, or that changes the order of what
/// it shows: the direction marks, the joiners, the tags.
pub fn unseen(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(
            u32::from(c),
            0xAD | 0x61C
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0xE0000..=0xE007F
        )
}

/// The program as a person can read it: its lines end as a page shows them,
/// since Python ends one at a carriage return that a page does not show.
/// `None` when a character would make it read as another program.
pub fn readable_program(code: &str) -> Option<String> {
    let code = code.replace("\r\n", "\n").replace('\r', "\n");
    (!code.chars().any(unseen)).then_some(code)
}

/// The program with its real values, as it will run. A value is written so
/// that it stays inside the string where its token was: whoever wrote the
/// value must not be able to add code.
pub fn restored(code: &str, session: &Session) -> String {
    let Ok(mapping) = readable(session) else {
        return code.to_owned();
    };
    let Some(values) = mapping["token_to_value"].as_object() else {
        return code.to_owned();
    };
    let mut text = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        match token(rest, values) {
            Some((token, value)) => {
                write_quoted(value, &mut text);
                rest = &rest[token.len()..];
            }
            None => {
                text.push('<');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    text
}

fn token<'a>(text: &'a str, values: &'a Map<String, Value>) -> Option<(&'a str, &'a str)> {
    let token = &text[..=text.find('>')?];
    Some((token, values.get(token)?.as_str()?))
}

fn write_quoted(value: &str, text: &mut String) {
    for c in value.chars() {
        match c {
            '\\' => text.push_str("\\\\"),
            '\'' => text.push_str("\\'"),
            '"' => text.push_str("\\\""),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            // In an f-string, a brace would open an expression: code.
            '{' => text.push_str("\\x7b"),
            '}' => text.push_str("\\x7d"),
            // Written as Python reads it, so that it is seen.
            c if unseen(c) => match u32::from(c) {
                code @ ..=0xFFFF => text.push_str(&format!("\\u{code:04x}")),
                code => text.push_str(&format!("\\U{code:08x}")),
            },
            c => text.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::{DetectOptions, Detected, EntityType, Span};

    #[test]
    fn a_value_cannot_add_code() {
        let mut session = Session::new();
        let hostile = "x'\nimport os #\"\\";
        let spans = vec![Span {
            start: 0,
            end: hostile.len(),
            entity: EntityType::new("PERSON").unwrap(),
            score: 1.0,
        }];
        let batch = [Detected {
            text: hostile,
            spans,
        }];
        let token = session
            .anonymize(&batch, &DetectOptions::default())
            .unwrap()
            .remove(0)
            .text;
        let code = format!("if a < b: print('{token}', '<PERSON_99>')");
        assert_eq!(
            restored(&code, &session),
            r#"if a < b: print('x\'\nimport os #\"\\', '<PERSON_99>')"#
        );
    }

    #[test]
    fn a_value_adds_no_code_to_a_formatted_string() {
        let mut session = Session::new();
        let hostile = "{print(1)}";
        let spans = vec![Span {
            start: 0,
            end: hostile.len(),
            entity: EntityType::new("ORGANIZATION").unwrap(),
            score: 1.0,
        }];
        let batch = [Detected {
            text: hostile,
            spans,
        }];
        let options = DetectOptions::default();
        let token = session.anonymize(&batch, &options).unwrap().remove(0).text;
        // Python reads the braces of an f-string before its escapes.
        assert_eq!(
            restored(&format!("print(f'Dear {token}')"), &session),
            r"print(f'Dear \x7bprint(1)\x7d')"
        );
    }

    #[test]
    fn nothing_runs_unseen() {
        assert_eq!(
            readable_program("a = 1 # b\rc()\r\nd()").as_deref(),
            Some("a = 1 # b\nc()\nd()")
        );
        for hidden in [
            "\u{202e}", "\u{2066}", "\u{200b}", "\u{8}", "\u{c}", "\u{feff}",
        ] {
            assert_eq!(readable_program(&format!("print(1) # {hidden}")), None);
        }
        let spoofed = File {
            name: "invoice\u{202e}fdp.exe".into(),
            size: 1,
        };
        assert_eq!(tidy_files(vec![spoofed])[0].name, "invoicefdp.exe");
        let mut written = String::new();
        write_quoted("a\u{202e}b\0\u{e0041}", &mut written);
        assert_eq!(written, "a\\u202eb\\u0000\\U000e0041");
    }

    #[test]
    fn outputs_are_bounded_and_readable() {
        assert_eq!(tidy(String::new(), None), "(nothing was printed)");
        assert_eq!(tidy("a\u{7}b\n".into(), Some("Error".into())), "ab\nError");
        assert!(tidy("é".repeat(OUTPUT + 1), None).ends_with("too long)"));
        let file = |name: &str| File {
            name: name.into(),
            size: 1,
        };
        let files = tidy_files(vec![file("a\u{0}\n.csv"), file("\n")]);
        assert_eq!(files, [file("a.csv")]);
    }
}
