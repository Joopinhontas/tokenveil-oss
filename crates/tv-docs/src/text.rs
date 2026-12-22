//! Plain formats: text, Markdown, CSV, logs and JSON.

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};

use crate::rewrite::{Editor, Piece, Search};
use crate::{Damage, DocError};

/// Numbers shorter than this are never searched on their own.
pub(crate) const MIN_NUMBER_DIGITS: usize = 7;

/// How a text file is written, kept for its copy.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Charset {
    encoding: &'static Encoding,
    marked: bool,
}

/// UTF-8, or UTF-16 with its mark. Anything else is read as Windows-1252, the
/// usual encoding of older exports.
fn decode(bytes: &[u8]) -> Result<(String, Charset), DocError> {
    if let Some((encoding, length)) = Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(&bytes[length..]);
        let marked = true;
        return Ok((text.into_owned(), Charset { encoding, marked }));
    }
    if bytes.contains(&0) {
        return Err(DocError::Damaged(Damage::NotText));
    }
    let (encoding, text) = match std::str::from_utf8(bytes) {
        Ok(text) => (UTF_8, text.to_owned()),
        Err(_) => {
            let (text, _) = WINDOWS_1252.decode_without_bom_handling(bytes);
            (WINDOWS_1252, text.into_owned())
        }
    };
    let marked = false;
    Ok((text, Charset { encoding, marked }))
}

fn encode(text: &str, charset: Charset) -> Vec<u8> {
    let mut out = Vec::new();
    if charset.encoding == UTF_16LE || charset.encoding == UTF_16BE {
        let little = charset.encoding == UTF_16LE;
        for unit in std::iter::once(0xfeff).chain(text.encode_utf16()) {
            out.extend(if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        return out;
    }
    if charset.encoding == WINDOWS_1252 {
        let (bytes, _, lossy) = WINDOWS_1252.encode(text);
        if !lossy {
            return bytes.into_owned();
        }
        // A restored value needs more than this old encoding.
    }
    if charset.marked {
        out.extend(b"\xef\xbb\xbf");
    }
    out.extend(text.as_bytes());
    out
}

/// A fragment of a JSON file.
enum Token {
    /// Punctuation, spaces and short numbers, left as they are.
    Raw(String),
    /// A string: how it is written, and what it says.
    Text {
        raw: String,
        value: String,
    },
    Number(String),
}

enum Content {
    Plain(String),
    Json(Vec<Token>),
}

pub(crate) struct TextFile {
    content: Content,
    charset: Charset,
}

impl TextFile {
    /// With `json`, strings are read without their escapes, where a name can
    /// hide. A file that is not valid JSON is read as plain text.
    pub fn read(bytes: &[u8], json: bool) -> Result<Self, DocError> {
        let (text, charset) = decode(bytes)?;
        let content = match json.then(|| scan(&text)).flatten() {
            Some(tokens) => Content::Json(tokens),
            None => Content::Plain(text),
        };
        Ok(Self { content, charset })
    }

    /// The file as written.
    pub fn into_text(self) -> String {
        match self.content {
            Content::Plain(text) => text,
            Content::Json(tokens) => write(&tokens),
        }
    }

    pub fn write(&self) -> Vec<u8> {
        match &self.content {
            Content::Plain(text) => encode(text, self.charset),
            Content::Json(tokens) => encode(&write(tokens), self.charset),
        }
    }

    pub fn visit(&mut self, editor: &mut dyn Editor) {
        let tokens = match &mut self.content {
            Content::Plain(text) => {
                editor.edit(Search::Detect, &mut [Piece::Text(text)]);
                return;
            }
            Content::Json(tokens) => tokens,
        };
        for token in tokens {
            match token {
                Token::Raw(_) => {}
                Token::Text { raw, value } => {
                    if editor.edit_one(Search::Detect, value) {
                        *raw = quoted(value);
                    }
                }
                Token::Number(number) => {
                    if editor.edit_one(Search::Detect, number) {
                        *token = Token::Raw(quoted(number));
                    }
                }
            }
        }
    }
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

fn write(tokens: &[Token]) -> String {
    tokens
        .iter()
        .map(|token| match token {
            Token::Raw(raw) | Token::Text { raw, .. } | Token::Number(raw) => raw.as_str(),
        })
        .collect()
}

/// Cuts JSON, or a sequence of JSON values one after the other, into tokens.
fn scan(text: &str) -> Option<Vec<Token>> {
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<serde::de::IgnoredAny>();
    if !values.all(|value| value.is_ok()) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let (mut raw, mut at) = (0, 0);
    while at < bytes.len() {
        let start = at;
        let token = if bytes[at] == b'"' {
            at += 1;
            while *bytes.get(at)? != b'"' {
                at += if bytes[at] == b'\\' { 2 } else { 1 };
            }
            at += 1;
            let written = text.get(start..at)?;
            Token::Text {
                raw: written.to_owned(),
                // A lone surrogate is valid JSON but not text: such a string
                // is searched as it is written.
                value: serde_json::from_str(written)
                    .unwrap_or_else(|_| written.trim_matches('"').to_owned()),
            }
        } else if bytes[at].is_ascii_digit() || bytes[at] == b'-' {
            while at < bytes.len()
                && matches!(bytes[at], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
            {
                at += 1;
            }
            let digits = bytes[start..at].iter().filter(|b| b.is_ascii_digit());
            if digits.count() < MIN_NUMBER_DIGITS {
                continue;
            }
            Token::Number(text.get(start..at)?.to_owned())
        } else {
            at += 1;
            continue;
        };
        if raw < start {
            tokens.push(Token::Raw(text.get(raw..start)?.to_owned()));
        }
        tokens.push(token);
        raw = at;
    }
    if raw < text.len() {
        tokens.push(Token::Raw(text.get(raw..)?.to_owned()));
    }
    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Upper;

    impl Editor for Upper {
        fn edit(&mut self, _: Search, pieces: &mut [Piece<'_>]) -> bool {
            for piece in pieces {
                if let Piece::Text(text) = piece {
                    **text = format!("<{text}>");
                }
            }
            true
        }
        fn touches(&mut self, _: Search, _: &str, _: &[std::ops::Range<usize>]) -> bool {
            false
        }
    }

    #[test]
    fn every_charset_survives_a_round_trip() {
        let text = "Ren\u{e9}e, 12 \u{20ac}";
        let utf16 = |encoding| {
            let marked = true;
            encode(text, Charset { encoding, marked })
        };
        let files = [
            text.as_bytes().to_vec(),
            [b"\xef\xbb\xbf", text.as_bytes()].concat(),
            utf16(UTF_16LE),
            utf16(UTF_16BE),
            b"Ren\xe9e, 12 \x80".to_vec(),
        ];
        for bytes in files {
            let file = TextFile::read(&bytes, false).unwrap();
            assert_eq!(file.write(), bytes);
            assert_eq!(file.into_text(), text);
        }
        assert!(TextFile::read(b"PK\0\x01", false).is_err());
    }

    #[test]
    fn a_value_outside_the_old_charset_switches_to_utf_8() {
        let charset = Charset {
            encoding: WINDOWS_1252,
            marked: false,
        };
        assert_eq!(encode("\u{142}", charset), "\u{142}".as_bytes());
    }

    #[test]
    fn json_is_edited_inside_its_strings_only() {
        let json = r#"{"a\u0062": ["x\"y", 12, 33612345678, -1.5e3, null]}
{"z": true}"#;
        let mut file = TextFile::read(json.as_bytes(), true).unwrap();
        assert_eq!(file.write(), json.as_bytes());
        file.visit(&mut Upper);
        let text = file.into_text();
        let expected = r#"{"<ab>": ["<x\"y>", 12, "<33612345678>", -1.5e3, null]}
{"<z>": true}"#;
        assert_eq!(text, expected);
    }

    #[test]
    fn broken_json_is_plain_text() {
        for broken in [r#"{"a": "#, r#""abc"#, "{'a': 1}", "\"\\"] {
            let file = TextFile::read(broken.as_bytes(), true).unwrap();
            assert!(matches!(file.content, Content::Plain(_)), "{broken}");
        }
    }
}
