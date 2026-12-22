//! JSON parsing that remembers where every value sits in the source.
//!
//! Providers compare a conversation byte for byte with what they received
//! before (prompt cache, signed reasoning). So a body is never serialised
//! again: changed literals are spliced into the original bytes.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

/// Objects and arrays inside each other. A conversation uses about ten, and a
/// tool schema rarely thirty. Below the own limit of `serde_json`, 128, so that
/// the refusal says what is wrong.
pub const MAX_DEPTH: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JsonError {
    #[error("the body is not valid JSON")]
    Malformed,
    #[error("the JSON is nested too deeply")]
    TooDeep,
    /// Readers disagree on which duplicate wins, so one of them could be
    /// analysed here and the other one read by the provider.
    #[error("the JSON repeats a key in the same object")]
    DuplicateKey,
}

#[derive(Debug)]
pub struct Text<'a> {
    /// Position of the literal, with the quotes of a string.
    pub at: Range<usize>,
    pub value: Cow<'a, str>,
}

#[derive(Debug)]
pub enum Node<'a> {
    Object(Vec<(Text<'a>, Node<'a>)>),
    Array(Vec<Node<'a>>),
    String(Text<'a>),
    Number(Text<'a>),
    /// `true`, `false` or `null`.
    Literal,
}

impl<'a> Node<'a> {
    pub fn get(&self, key: &str) -> Option<&Node<'a>> {
        match self {
            Node::Object(members) => members.iter().find(|(k, _)| k.value == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::String(text) => Some(&text.value),
            _ => None,
        }
    }

    /// Text of the string member `key`.
    pub fn str_of(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Node::as_str)
    }
}

pub fn parse(source: &str) -> Result<Node<'_>, JsonError> {
    if depth(source) > MAX_DEPTH {
        return Err(JsonError::TooDeep);
    }
    // serde_json checks the grammar, so the reader below only has to locate
    // values in a document already known to be valid.
    serde_json::from_str::<serde::de::IgnoredAny>(source).map_err(|_| JsonError::Malformed)?;
    Reader { source, at: 0 }.value()
}

/// Parses text that may be a JSON object or array, as tool arguments are.
pub fn parse_container(source: &str) -> Option<Node<'_>> {
    is_container(source).then(|| parse(source).ok()).flatten()
}

/// Whether the text opens like a JSON object or array.
pub fn is_container(source: &str) -> bool {
    matches!(source.trim_start().as_bytes().first(), Some(b'{' | b'['))
}

/// How many objects and arrays are open at once, at most. Counted before any
/// recursive reading, strings excluded.
pub fn depth(source: &str) -> usize {
    let (mut open, mut deepest) = (0_usize, 0);
    let (mut quoted, mut escaped) = (false, false);
    for byte in source.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'{' | b'[' => {
                open += 1;
                deepest = deepest.max(open);
            }
            b'}' | b']' => open = open.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

struct Reader<'a> {
    source: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn value(&mut self) -> Result<Node<'a>, JsonError> {
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Ok(Node::String(self.string()?)),
            b't' | b'f' | b'n' => {
                self.scalar();
                Ok(Node::Literal)
            }
            _ => Ok(Node::Number(self.scalar())),
        }
    }

    fn object(&mut self) -> Result<Node<'a>, JsonError> {
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        self.at += 1;
        loop {
            match self.peek()? {
                b'}' => break,
                b',' => self.at += 1,
                _ => {
                    let key = self.string()?;
                    if !seen.insert(key.value.clone()) {
                        return Err(JsonError::DuplicateKey);
                    }
                    if self.peek()? != b':' {
                        return Err(JsonError::Malformed);
                    }
                    self.at += 1;
                    members.push((key, self.value()?));
                }
            }
        }
        self.at += 1;
        Ok(Node::Object(members))
    }

    fn array(&mut self) -> Result<Node<'a>, JsonError> {
        let mut items = Vec::new();
        self.at += 1;
        loop {
            match self.peek()? {
                b']' => break,
                b',' => self.at += 1,
                _ => items.push(self.value()?),
            }
        }
        self.at += 1;
        Ok(Node::Array(items))
    }

    fn string(&mut self) -> Result<Text<'a>, JsonError> {
        self.peek()?;
        let start = self.at;
        let bytes = self.source.as_bytes();
        let mut end = start + 1;
        let mut escaped = false;
        loop {
            match bytes.get(end).ok_or(JsonError::Malformed)? {
                b'"' => break,
                b'\\' => {
                    escaped = true;
                    end += 2;
                }
                _ => end += 1,
            }
        }
        self.at = end + 1;
        let literal = &self.source[start..self.at];
        let value = if escaped {
            Cow::Owned(serde_json::from_str(literal).map_err(|_| JsonError::Malformed)?)
        } else {
            Cow::Borrowed(&literal[1..literal.len() - 1])
        };
        Ok(Text {
            at: start..self.at,
            value,
        })
    }

    fn scalar(&mut self) -> Text<'a> {
        let start = self.at;
        let rest = &self.source.as_bytes()[start..];
        let len = rest
            .iter()
            .position(|b| matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'))
            .unwrap_or(rest.len());
        self.at += len;
        Text {
            at: start..self.at,
            value: Cow::Borrowed(&self.source[start..self.at]),
        }
    }

    fn peek(&mut self) -> Result<u8, JsonError> {
        let bytes = self.source.as_bytes();
        while matches!(bytes.get(self.at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
        bytes.get(self.at).copied().ok_or(JsonError::Malformed)
    }
}

/// Writes `text` as a JSON string literal, quotes included.
pub fn quote(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// Replaces ranges of `source`, given in document order.
pub fn splice(source: &str, edits: &[(Range<usize>, String)]) -> String {
    let added: usize = edits.iter().map(|(_, new)| new.len()).sum();
    let mut out = String::with_capacity(source.len() + added);
    let mut cursor = 0;
    for (range, new) in edits {
        out.push_str(&source[cursor..range.start]);
        out.push_str(new);
        cursor = range.end;
    }
    out.push_str(&source[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_values_and_splices_without_touching_the_rest() {
        let source = "{ \"a\" : [1.0, \"x\\ny\", {}] ,\"b\":null}";
        let root = parse(source).unwrap();
        let Some(Node::Array(items)) = root.get("a") else {
            panic!("array expected")
        };
        let Node::String(text) = &items[1] else {
            panic!("string expected")
        };
        assert_eq!(text.value, "x\ny");
        let edits = [(text.at.clone(), quote("é\""))];
        assert_eq!(
            splice(source, &edits),
            "{ \"a\" : [1.0, \"é\\\"\", {}] ,\"b\":null}"
        );
    }

    #[test]
    fn refuses_what_readers_could_interpret_differently() {
        assert_eq!(parse("{\"a\":1,}").unwrap_err(), JsonError::Malformed);
        assert_eq!(parse("{} {}").unwrap_err(), JsonError::Malformed);
        assert_eq!(
            parse("{\"a\":1,\"\\u0061\":2}").unwrap_err(),
            JsonError::DuplicateKey
        );
        assert_eq!(parse("[\"\\ud800\"]").unwrap_err(), JsonError::Malformed);
        let deep = "[".repeat(200) + &"]".repeat(200);
        assert_eq!(parse(&deep).unwrap_err(), JsonError::TooDeep);
    }
}
