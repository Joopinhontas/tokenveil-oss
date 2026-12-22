//! Alternative readings of a text, each with the way back to its bytes.
//!
//! Rules never run on the raw input only: a value can hide behind zero-width
//! characters, look-alike letters or several layers of escaping. A [`View`] is
//! the text after one such transformation, and [`View::origin`] converts a
//! range of the view into the range of the input that produced it.

use std::borrow::Cow;
use std::ops::Range;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Escapes can be nested (JSON inside JSON inside a URL).
const MAX_DECODING_ROUNDS: usize = 3;

pub(crate) struct View<'a> {
    pub(crate) text: Cow<'a, str>,
    /// Input range behind each byte of `text`. `None` when they are the same.
    map: Option<Vec<(u32, u32)>>,
}

impl<'a> View<'a> {
    /// Input range that produced `range`.
    pub(crate) fn origin(&self, range: Range<usize>) -> Range<usize> {
        match &self.map {
            None => range,
            Some(map) => {
                let at = |i: usize| map.get(i).copied().unwrap_or_default();
                let end = at(range.end.saturating_sub(1)).1 as usize;
                at(range.start).0 as usize..end
            }
        }
    }

    /// The input with invisible characters removed and look-alikes folded.
    pub(crate) fn folded(input: &'a str) -> Self {
        if input.is_ascii() || !needs_folding(input) {
            return View {
                text: Cow::Borrowed(input),
                map: None,
            };
        }
        let mut out = Builder::with_capacity(input.len());
        let mut chars = input.char_indices().peekable();
        let mut word = WordScript::default();
        while let Some((start, c)) = chars.next() {
            let mut end = start + c.len_utf8();
            while let Some(&(at, mark)) = chars.peek() {
                if !is_combining_mark(mark) {
                    break;
                }
                end = at + mark.len_utf8();
                chars.next();
            }
            if is_invisible(c) {
                continue;
            }
            if end - start == c.len_utf8() && c.is_ascii() {
                out.push(c, start, end);
            } else if let Some(plain) = fold_char(c) {
                out.push(plain, start, end);
            } else if let Some(latin) =
                latin_lookalike(c).filter(|_| word.contains_latin(input, start))
            {
                out.push(latin, start, end);
            } else {
                for composed in input[start..end].nfkc() {
                    if !is_invisible(composed) {
                        out.push(composed, start, end);
                    }
                }
            }
        }
        out.finish()
    }

    /// Successive decodings of percent, HTML, JSON and unicode escapes, from
    /// the least to the most decoded. Empty when there is nothing to decode.
    pub(crate) fn decoded(&self) -> Vec<View<'static>> {
        let mut views: Vec<View<'static>> = Vec::new();
        for _ in 0..MAX_DECODING_ROUNDS {
            let next = match views.last() {
                Some(last) => last.decode_once(),
                None => self.decode_once(),
            };
            match next {
                Some(view) => views.push(view),
                None => break,
            }
        }
        views
    }

    /// The text with line breaks removed where they cut a long unbroken run,
    /// as terminals, mail clients and quoted replies do, with the positions of
    /// the removed breaks. `None` when no line ends that way.
    pub(crate) fn unwrapped(&self) -> Option<(View<'static>, Vec<usize>)> {
        let text = self.text.as_ref();
        let bytes = text.as_bytes();
        let joins = |b: u8| b.is_ascii_alphanumeric() || b"_-+/=.".contains(&b);
        let mut out = Builder::with_capacity(text.len());
        let mut breaks = Vec::new();
        let mut copied = 0;
        for at in memchr::memchr_iter(b'\n', bytes) {
            if at < copied {
                continue;
            }
            let mut before = at;
            while before > copied && matches!(bytes[before - 1], b'\r' | b'\\' | b' ') {
                before -= 1;
            }
            let mut after = at + 1;
            while after < bytes.len() && matches!(bytes[after], b' ' | b'\t' | b'>' | b'|') {
                after += 1;
            }
            let both = before > copied && after < bytes.len();
            if both && joins(bytes[before - 1]) && joins(bytes[after]) {
                out.copy(self, copied..before);
                breaks.push(out.text.len());
                copied = after;
            }
        }
        if breaks.is_empty() {
            return None;
        }
        out.copy(self, copied..text.len());
        Some((out.finish(), breaks))
    }

    fn decode_once(&self) -> Option<View<'static>> {
        let text = self.text.as_ref();
        let bytes = text.as_bytes();
        // Mail says so in a header; a pasted body only shows accents.
        let mail = text.contains("uoted-printable");
        if memchr::memchr3(b'%', b'&', b'\\', bytes).is_none()
            && !text.contains('+')
            && !mail
            && !["=C", "=D", "=E"].iter().any(|start| text.contains(start))
        {
            return None;
        }
        let mut out = Builder::with_capacity(text.len());
        let mut changed = false;
        let mut plain = 0;
        let mut at = 0;
        let mut query_value = false;
        while at < bytes.len() {
            let found = match bytes[at] {
                b'%' => hexadecimal(b'%', &bytes[at..]),
                b'=' if mail && bytes[at..].starts_with(b"=\n") => Some(Decoded::none(2)),
                b'=' if mail && bytes[at..].starts_with(b"=\r\n") => Some(Decoded::none(3)),
                b'=' => hexadecimal(b'=', &bytes[at..]).filter(|run| {
                    mail || run
                        .chars
                        .iter()
                        .all(|(c, _)| c.is_alphabetic() && !c.is_ascii())
                }),
                b'&' => html_entity(&text[at..]),
                b'\\' => backslash(&text[at..]),
                b'+' if query_value => Some(Decoded::one(' ', 1)),
                _ => None,
            };
            match bytes[at] {
                b'=' => query_value = query_value || is_query_key(&bytes[..at]),
                b'&' | b'#' | b'"' | b'\'' | b'<' | b'>' => query_value = false,
                b if b.is_ascii_whitespace() => query_value = false,
                _ => {}
            }
            let Some(decoded) = found else {
                at += 1;
                continue;
            };
            changed = true;
            out.copy(self, plain..at);
            for (c, range) in decoded.chars {
                let origin = self.origin(at + range.start..at + range.end);
                out.push(c, origin.start, origin.end);
            }
            at += decoded.length;
            plain = at;
        }
        if !changed {
            return None;
        }
        out.copy(self, plain..text.len());
        Some(out.finish())
    }
}

struct Builder {
    text: String,
    map: Vec<(u32, u32)>,
}

impl Builder {
    fn with_capacity(bytes: usize) -> Self {
        Self {
            text: String::with_capacity(bytes),
            map: Vec::with_capacity(bytes),
        }
    }

    /// Offsets fit in 32 bits: the engine refuses larger inputs first.
    fn push(&mut self, c: char, start: usize, end: usize) {
        self.text.push(c);
        self.map.resize(self.text.len(), (start as u32, end as u32));
    }

    fn copy(&mut self, from: &View<'_>, range: Range<usize>) {
        for (i, c) in from.text[range.clone()].char_indices() {
            let start = range.start + i;
            let origin = from.origin(start..start + c.len_utf8());
            self.push(c, origin.start, origin.end);
        }
    }

    fn finish(self) -> View<'static> {
        View {
            text: Cow::Owned(self.text),
            map: Some(self.map),
        }
    }
}

struct Decoded {
    /// Each character with the range of the escape that produced it.
    chars: Vec<(char, Range<usize>)>,
    length: usize,
}

impl Decoded {
    /// An escape that stands for nothing.
    fn none(length: usize) -> Self {
        Self {
            chars: Vec::new(),
            length,
        }
    }

    fn one(c: char, length: usize) -> Self {
        Self {
            chars: vec![(c, 0..length)],
            length,
        }
    }
}

/// A run of `%XX` or `=XX`, when it is valid printable UTF-8.
fn hexadecimal(mark: u8, bytes: &[u8]) -> Option<Decoded> {
    let mut raw = Vec::new();
    while let Some(&[first, high, low]) = bytes.get(raw.len() * 3..raw.len() * 3 + 3) {
        if first != mark {
            break;
        }
        let digit = |b: u8| char::from(b).to_digit(16);
        let (Some(high), Some(low)) = (digit(high), digit(low)) else {
            break;
        };
        raw.push((high * 16 + low) as u8);
    }
    let decoded = std::str::from_utf8(&raw).ok().filter(|s| !s.is_empty())?;
    if decoded
        .chars()
        .any(|c| c.is_control() && !c.is_whitespace())
    {
        return None;
    }
    let chars = decoded
        .char_indices()
        .map(|(i, c)| (c, i * 3..(i + c.len_utf8()) * 3))
        .collect();
    Some(Decoded {
        chars,
        length: raw.len() * 3,
    })
}

#[rustfmt::skip]
const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", ' '),
    ("rsquo", '\''), ("lsquo", '\''), ("commat", '@'), ("period", '.'), ("euro", '€'),
    ("aacute", 'á'), ("acirc", 'â'), ("agrave", 'à'), ("auml", 'ä'), ("ccedil", 'ç'),
    ("Ccedil", 'Ç'), ("eacute", 'é'), ("Eacute", 'É'), ("ecirc", 'ê'), ("egrave", 'è'),
    ("euml", 'ë'), ("iacute", 'í'), ("icirc", 'î'), ("iuml", 'ï'), ("ntilde", 'ñ'),
    ("oacute", 'ó'), ("ocirc", 'ô'), ("ouml", 'ö'), ("szlig", 'ß'), ("uacute", 'ú'),
    ("ucirc", 'û'), ("ugrave", 'ù'), ("uuml", 'ü'),
];

fn html_entity(text: &str) -> Option<Decoded> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let name = &text[1..end];
    let decoded = match name.strip_prefix('#') {
        Some(number) => {
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code).filter(|c| !c.is_control() || c.is_whitespace())?
        }
        None => ENTITIES.iter().find(|(n, _)| *n == name)?.1,
    };
    let decoded = if decoded == '\u{a0}' { ' ' } else { decoded };
    Some(Decoded::one(decoded, end + 1))
}

fn backslash(text: &str) -> Option<Decoded> {
    let hex = |from: usize, digits: usize| {
        let digits = text.get(from..from + digits)?;
        u32::from_str_radix(digits, 16).ok()
    };
    let simple = |c| Some(Decoded::one(c, 2));
    match text.as_bytes().get(1)? {
        b'n' => simple('\n'),
        b'r' => simple('\r'),
        b't' => simple('\t'),
        b'"' => simple('"'),
        b'\'' => simple('\''),
        b'/' => simple('/'),
        b'\\' => simple('\\'),
        b'x' => {
            let c = char::from_u32(hex(2, 2)?).filter(|c| !c.is_control())?;
            Some(Decoded::one(c, 4))
        }
        b'u' => {
            if let Some(braced) = text.strip_prefix("\\u{") {
                let end = braced.bytes().take(7).position(|b| b == b'}')?;
                let c = char::from_u32(u32::from_str_radix(&braced[..end], 16).ok()?)?;
                return Some(Decoded::one(c, end + 4));
            }
            let high = hex(2, 4)?;
            if (0xd800..0xdc00).contains(&high) && text.get(6..8) == Some("\\u") {
                let low = hex(8, 4).filter(|low| (0xdc00..0xe000).contains(low))?;
                let c = char::from_u32(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00))?;
                return Some(Decoded::one(c, 12));
            }
            Some(Decoded::one(char::from_u32(high)?, 6))
        }
        _ => None,
    }
}

/// Whether `before`, which ends where an `=` starts, finishes with `?key` or `&key`.
fn is_query_key(before: &[u8]) -> bool {
    let key = before
        .iter()
        .rev()
        .take(64)
        .take_while(|b| b.is_ascii_alphanumeric() || b"_-.%[]".contains(b))
        .count();
    let start = before.len().wrapping_sub(key + 1);
    key > 0 && matches!(before.get(start), Some(b'?' | b'&' | b';'))
}

fn needs_folding(text: &str) -> bool {
    text.chars().any(|c| {
        !c.is_ascii()
            && (is_invisible(c)
                || is_combining_mark(c)
                || fold_char(c).is_some()
                || latin_lookalike(c).is_some()
                || !unicode_normalization::is_nfkc(c.encode_utf8(&mut [0; 4])))
    })
}

fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e007f}')
}

/// Spaces, dashes, quotes and digits that stand for an ASCII character.
#[rustfmt::skip]
fn fold_char(c: char) -> Option<char> {
    let digit = |zero: char| char::from_digit(c as u32 - zero as u32, 10);
    match c {
        '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => Some(' '),
        '\u{85}' | '\u{2028}' | '\u{2029}' => Some('\n'),
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{fe58}' | '\u{fe63}' => Some('-'),
        '\u{2018}'..='\u{201b}' | '\u{2032}' | '\u{2bc}' => Some('\''),
        '\u{201c}'..='\u{201f}' | '\u{ab}' | '\u{bb}' | '\u{2033}' => Some('"'),
        '\u{2024}' => Some('.'),
        '\u{660}'..='\u{669}' => digit('\u{660}'),
        '\u{6f0}'..='\u{6f9}' => digit('\u{6f0}'),
        '\u{966}'..='\u{96f}' => digit('\u{966}'),
        _ => None,
    }
}

/// Cyrillic and Greek letters drawn like a Latin one.
fn latin_lookalike(c: char) -> Option<char> {
    const FROM: &str = "аеорсхуіјѕһԁԛԝАВЕКМНОРСТХУІЈЅοανρυικΑΒΕΖΗΙΚΜΝΟΡΤΥΧ";
    const TO: &str = "aeopcxyijshdqwABEKMHOPCTXYIJSoavpuikABEZHIKMNOPTYX";
    if !('\u{370}'..='\u{52f}').contains(&c) {
        return None;
    }
    let index = FROM.chars().position(|x| x == c)?;
    TO.chars().nth(index)
}

/// Remembers the last word examined: a word is folded only when it mixes
/// scripts, so genuine Russian or Greek text is left alone.
#[derive(Default)]
struct WordScript {
    range: Range<usize>,
    latin: bool,
}

impl WordScript {
    fn contains_latin(&mut self, text: &str, at: usize) -> bool {
        if !self.range.contains(&at) {
            let part = |c: char| c.is_alphanumeric() || "._-@".contains(c);
            let start = text[..at]
                .char_indices()
                .rev()
                .take_while(|(_, c)| part(*c))
                .last()
                .map_or(at, |(i, _)| i);
            let end = text[at..].find(|c| !part(c)).map_or(text.len(), |i| at + i);
            self.latin = text[start..end].bytes().any(|b| b.is_ascii_alphanumeric());
            self.range = start..end;
        }
        self.latin
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the folded text and that `needle` maps back to `original`.
    fn folds(input: &str, expected: &str, needle: &str, original: &str) {
        let view = View::folded(input);
        assert_eq!(view.text, expected);
        let start = view.text.find(needle).unwrap();
        assert_eq!(&input[view.origin(start..start + needle.len())], original);
    }

    fn decodes(input: &str, needle: &str, original: &str) {
        let base = View::folded(input);
        let views = base.decoded();
        let view = views.last().expect("nothing decoded");
        let start = view.text.find(needle).expect("value absent once decoded");
        assert_eq!(&input[view.origin(start..start + needle.len())], original);
    }

    #[test]
    fn plain_text_is_borrowed() {
        for text in ["plain", "déjà vu à Besançon"] {
            assert!(View::folded(text).map.is_none());
        }
        assert_eq!(View::folded("Привет, мир").text, "Привет, мир");
    }

    #[test]
    fn folding_maps_back() {
        folds(
            "x 10.3\u{200b}7.1 y",
            "x 10.37.1 y",
            "10.37.1",
            "10.3\u{200b}7.1",
        );
        folds("a\u{a0}b", "a b", "a b", "a\u{a0}b");
        folds("ip １０.３", "ip 10.3", "10.3", "１０.３");
        folds("Zoe\u{301} L", "Zoé L", "Zoé", "Zoe\u{301}");
        folds("x@bоrе.cоm", "x@bore.com", "bore.com", "bоrе.cоm");
        folds("Иван x@y\u{ad}z", "Иван x@yz", "yz", "y\u{ad}z");
    }

    #[test]
    fn decoding_maps_back() {
        decodes("q=a%40b.fr&x", "a@b.fr", "a%40b.fr");
        decodes("q=a%2540b.fr", "a@b.fr", "a%2540b.fr");
        decodes("M%C3%BCller", "Müller", "M%C3%BCller");
        decodes("06&nbsp;25", "06 25", "06&nbsp;25");
        decodes("a&#64;b &#x40;", "a@b", "a&#64;b");
        decodes(r#"{"k":"a\u0040b"}"#, "a@b", r"a\u0040b");
        decodes(r#"{\"k\": \"v\"}"#, "\"v\"", r#"\"v\""#);
        decodes(r"\ud83d\ude00!", "😀", r"\ud83d\ude00");
        decodes("/s?q=jean+dupont&p=1", "jean dupont", "jean+dupont");
    }

    #[test]
    fn quoted_printable_mail_is_read() {
        decodes("de S=C3=A9verine Au=C3=A9", "Séverine", "S=C3=A9verine");
        decodes(
            "Content-Transfer-Encoding: quoted-printable\n\nclaire=40x.fr",
            "claire@x.fr",
            "claire=40x.fr",
        );
        decodes(
            "Content-Transfer-Encoding: quoted-printable\n\nMarch=\netti",
            "Marchetti",
            "March=\netti",
        );
        assert!(View::folded("a=C3 and b=EF").decoded().is_empty());
    }

    #[test]
    fn text_without_escape_has_no_decoding() {
        for text in ["1 + 1", "100% sure", "a & b", r"C:\dir", "a=b+c"] {
            assert!(View::folded(text).decoded().is_empty(), "{text}");
        }
    }

    #[test]
    fn wrapped_runs_are_joined() {
        let view = View::folded("> abcd\n> efgh ij\nkl");
        let (joined, breaks) = view.unwrapped().unwrap();
        assert_eq!(joined.text, "> abcdefgh ijkl");
        assert_eq!(breaks, [6, 13]);
        assert_eq!(joined.origin(2..10), 2..13);
    }
}
