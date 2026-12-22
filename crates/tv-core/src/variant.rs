//! Other spellings of a value the session knows.
//!
//! The search compares bytes, so `LEBRUN`, `Zo\u00e9` or `zoe%40corp` would
//! leave in clear when `Lebrun`, `Zoé` or `zoe@corp` is known. A [`View`] is
//! a text decoded then folded (case, accents, spaces), with the way back to
//! the original bytes. A value found in a view is masked in the original,
//! where the bytes it covers become a value of their own: the round trip
//! stays exact.

/// What is undone before folding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decoding {
    None,
    /// Escapes of a JSON string: nested JSON keeps them in the text.
    Json,
    /// `%XX`, as in URLs.
    Percent,
    /// `&amp;`, `&#233;`, `&eacute;`.
    Html,
    /// A run of base64 that decodes to readable text, such as the values
    /// of a Kubernetes secret or the parts of a JWT.
    Base64,
    /// Not an encoding: separators are dropped, to compare long numbers
    /// however they are grouped. Only searched for the values that need it.
    Compact,
}

impl Decoding {
    /// The decodings that undo an encoding.
    pub(crate) const ENCODED: [Decoding; 4] = [
        Decoding::Json,
        Decoding::Percent,
        Decoding::Html,
        Decoding::Base64,
    ];

    pub(crate) const ALL: [Decoding; 5] = [
        Decoding::None,
        Decoding::Json,
        Decoding::Percent,
        Decoding::Html,
        Decoding::Base64,
    ];

    fn trigger(self) -> Option<char> {
        match self {
            Decoding::None | Decoding::Base64 | Decoding::Compact => None,
            Decoding::Json => Some('\\'),
            Decoding::Percent => Some('%'),
            Decoding::Html => Some('&'),
        }
    }

    /// The character encoded at the start of `rest` and the bytes it takes.
    fn decode(self, rest: &str) -> Option<(char, usize)> {
        match self {
            Decoding::None | Decoding::Base64 | Decoding::Compact => None,
            Decoding::Json => json(rest.as_bytes()),
            Decoding::Percent => percent(rest.as_bytes()),
            Decoding::Html => html(rest),
        }
    }
}

fn hex(bytes: &[u8]) -> Option<u32> {
    let digits = std::str::from_utf8(bytes).ok()?;
    let plain = digits.bytes().all(|b| b.is_ascii_hexdigit());
    (plain && !digits.is_empty())
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}

fn json(rest: &[u8]) -> Option<(char, usize)> {
    if rest.first() != Some(&b'\\') {
        return None;
    }
    let simple = match rest.get(1)? {
        b'"' => '"',
        b'\\' => '\\',
        b'/' => '/',
        b'n' => '\n',
        b't' => '\t',
        b'r' => '\r',
        b'b' => '\u{8}',
        b'f' => '\u{c}',
        b'u' => {
            let unit = hex(rest.get(2..6)?)?;
            if (0xD800..0xDC00).contains(&unit) && rest.get(6..8) == Some(b"\\u") {
                let low = hex(rest.get(8..12)?)?;
                if (0xDC00..0xE000).contains(&low) {
                    let code = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                    return char::from_u32(code).map(|c| (c, 12));
                }
            }
            return char::from_u32(unit).map(|c| (c, 6));
        }
        _ => return None,
    };
    Some((simple, 2))
}

fn percent(rest: &[u8]) -> Option<(char, usize)> {
    let byte = |at: usize| -> Option<u8> {
        let part = rest.get(at * 3..at * 3 + 3)?;
        (part[0] == b'%')
            .then(|| hex(&part[1..]))
            .flatten()
            .and_then(|b| u8::try_from(b).ok())
    };
    let first = byte(0)?;
    let length = match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => return None,
    };
    let mut bytes = [first, 0, 0, 0];
    for (at, slot) in bytes.iter_mut().enumerate().take(length).skip(1) {
        *slot = byte(at)?;
    }
    let decoded = std::str::from_utf8(&bytes[..length]).ok()?;
    decoded.chars().next().map(|c| (c, length * 3))
}

fn html(rest: &str) -> Option<(char, usize)> {
    let inner = rest.strip_prefix('&')?;
    let end = inner.bytes().take(10).position(|b| b == b';')?;
    let name = &inner[..end];
    let decoded = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(digits) => hex(digits.as_bytes())?,
            None => number.parse().ok()?,
        };
        char::from_u32(code).filter(|c| *c != '\0')?
    } else {
        match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            "eacute" => 'é',
            "egrave" => 'è',
            "ecirc" => 'ê',
            "euml" => 'ë',
            "agrave" => 'à',
            "acirc" => 'â',
            "ccedil" => 'ç',
            "icirc" => 'î',
            "iuml" => 'ï',
            "ocirc" => 'ô',
            "ugrave" => 'ù',
            "ucirc" => 'û',
            "uuml" => 'ü',
            "Eacute" => 'É',
            "Egrave" => 'È',
            "Agrave" => 'À',
            "Ccedil" => 'Ç',
            _ => return None,
        }
    };
    Some((decoded, end + 2))
}

/// Shorter runs are words far more often than encoded values.
const MIN_BASE64_CHARS: usize = 8;

fn sextet(byte: u8) -> Option<u32> {
    Some(u32::from(match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => return None,
    }))
}

/// The text encoded by the base64 run that starts at `at`, and the length
/// of the run. Both alphabets, padding or not. `None` when the run is not
/// at a word start, is short, or does not decode to readable text: then it
/// is a word, an identifier or binary data, and stays as written.
fn base64(text: &str, at: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    if at > 0 && sextet(bytes[at - 1]).is_some() {
        return None;
    }
    let digits = bytes[at..]
        .iter()
        .take_while(|b| sextet(**b).is_some())
        .count();
    let padding = bytes[at + digits..]
        .iter()
        .take(2)
        .take_while(|b| **b == b'=')
        .count();
    if digits + padding < MIN_BASE64_CHARS || digits % 4 == 1 {
        return None;
    }
    let mut decoded = Vec::with_capacity(digits * 3 / 4);
    for group in bytes[at..at + digits].chunks(4) {
        let bits = group
            .iter()
            .filter_map(|b| sextet(*b))
            .fold(0, |bits, six| (bits << 6) | six)
            << (6 * (4 - group.len()));
        let whole = bits.to_be_bytes();
        decoded.extend_from_slice(&whole[1..group.len()]);
    }
    let readable = String::from_utf8(decoded).ok()?;
    let plain = !readable.is_empty() && !readable.chars().any(char::is_control);
    // "demander" decodes to three letters of three scripts. Encoded text
    // mixes cases, and reading a word this way costs a run of the engine.
    let mut letters = text[at..at + digits].chars().skip(1);
    let chance = letters.all(|c| c.is_ascii_lowercase()) && !readable.is_ascii();
    (plain && !chance).then_some((readable, digits + padding))
}

/// White space and the characters that join the words of a name or the
/// groups of a number: `claire.morel`, `claire_morel`, `06-39-98`. They all
/// fold to a space.
pub(crate) fn joins(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | '_' | '-' | '+')
}

/// What is dropped to compare a number without its separators.
pub(crate) fn separates(c: char) -> bool {
    joins(c) || matches!(c, '/' | '(' | ')')
}

/// Appends the folded form of one character: nothing for characters that
/// cannot be seen, a space for any white space, lowercase without accent
/// for letters.
fn fold_char(c: char, out: &mut String) {
    match c {
        '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{AD}' | '\u{300}'..='\u{36F}' => {}
        c if joins(c) => out.push(' '),
        c => {
            for lower in c.to_lowercase() {
                match lower {
                    'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => out.push('a'),
                    'ç' => out.push('c'),
                    'è' | 'é' | 'ê' | 'ë' => out.push('e'),
                    'ì' | 'í' | 'î' | 'ï' => out.push('i'),
                    'ñ' => out.push('n'),
                    'ò' | 'ó' | 'ô' | 'õ' | 'ö' => out.push('o'),
                    'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
                    'ý' | 'ÿ' => out.push('y'),
                    'œ' => out.push_str("oe"),
                    'æ' => out.push_str("ae"),
                    'ß' => out.push_str("ss"),
                    other => out.push(other),
                }
            }
        }
    }
}

/// The folded form of a value, to search for in a [`View`].
pub(crate) fn fold(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        fold_char(c, &mut out);
    }
    out
}

/// A stretch of the view and the original bytes it comes from.
struct Unit {
    view: usize,
    orig: usize,
    orig_end: usize,
    /// `None` for a run where each character became one character of the
    /// same length, so that offsets correspond one to one. Otherwise the
    /// single character, before folding, that this unit stands for.
    source: Option<char>,
    decoded: bool,
}

pub(crate) struct View {
    pub(crate) text: String,
    units: Vec<Unit>,
}

impl View {
    /// The text decoded then folded, to search for known values. `None`
    /// when the decoding changes nothing in this text: the plain view
    /// already covers it.
    pub(crate) fn folded(text: &str, decoding: Decoding) -> Option<View> {
        Self::build(text, decoding, true)
    }

    /// The text decoded and nothing else, to show to the engine. `None`
    /// when the text holds nothing to decode.
    pub(crate) fn decoded(text: &str, decoding: Decoding) -> Option<View> {
        (decoding != Decoding::None)
            .then(|| Self::build(text, decoding, false))
            .flatten()
    }

    fn build(text: &str, decoding: Decoding, fold: bool) -> Option<View> {
        if decoding.trigger().is_some_and(|c| !text.contains(c)) {
            return None;
        }
        let mut view = View {
            text: String::with_capacity(text.len()),
            units: Vec::new(),
        };
        let mut any_decoded = false;
        let trigger = decoding.trigger();
        let mut at = 0;
        while let Some(plain) = text[at..].chars().next() {
            if decoding == Decoding::Compact && separates(plain) {
                any_decoded = true;
                at += plain.len_utf8();
                continue;
            }
            if decoding == Decoding::Base64 {
                if let Some((readable, length)) = base64(text, at) {
                    // Every character stands for the whole run: a value
                    // found inside masks all of it.
                    for source in readable.chars() {
                        let start = view.text.len();
                        if fold {
                            fold_char(source, &mut view.text);
                        } else {
                            view.text.push(source);
                        }
                        if view.text.len() > start {
                            view.units.push(Unit {
                                view: start,
                                orig: at,
                                orig_end: at + length,
                                source: Some(source),
                                decoded: true,
                            });
                        }
                    }
                    any_decoded = true;
                    at += length;
                    continue;
                }
            }
            // Most text is ASCII with nothing to decode: one byte in, one
            // byte out, no table.
            if plain.is_ascii() && trigger != Some(plain) {
                let start = view.text.len();
                view.text.push(match plain {
                    _ if !fold => plain,
                    _ if joins(plain) => ' ',
                    _ => plain.to_ascii_lowercase(),
                });
                match view.units.last_mut() {
                    Some(run) if run.source.is_none() && run.orig_end == at => run.orig_end += 1,
                    _ => view.units.push(Unit {
                        view: start,
                        orig: at,
                        orig_end: at + 1,
                        source: None,
                        decoded: false,
                    }),
                }
                at += 1;
                continue;
            }
            let decoded = decoding.decode(&text[at..]);
            let (source, length) = decoded.unwrap_or((plain, plain.len_utf8()));
            let start = view.text.len();
            if fold {
                fold_char(source, &mut view.text);
            } else {
                view.text.push(source);
            }
            let written = &view.text[start..];
            let same =
                decoded.is_none() && written.len() == length && written.chars().nth(1).is_none();
            match view.units.last_mut() {
                _ if written.is_empty() => {}
                Some(run) if same && run.source.is_none() && run.orig_end == at => {
                    run.orig_end += length;
                }
                _ => view.units.push(Unit {
                    view: start,
                    orig: at,
                    orig_end: at + length,
                    source: (!same).then_some(source),
                    decoded: decoded.is_some(),
                }),
            }
            any_decoded |= decoded.is_some();
            at += length;
        }
        (decoding == Decoding::None || any_decoded).then_some(view)
    }

    fn unit(&self, at: usize) -> Option<&Unit> {
        let next = self.units.partition_point(|unit| unit.view <= at);
        self.units.get(next.checked_sub(1)?)
    }

    /// The original bytes behind the view range `start..end`.
    pub(crate) fn range(&self, start: usize, end: usize) -> Option<(usize, usize)> {
        let (first, last) = (self.unit(start)?, self.unit(end.checked_sub(1)?)?);
        let from = match first.source {
            None => first.orig + (start - first.view),
            Some(_) => first.orig,
        };
        let to = match last.source {
            None => last.orig + (end - last.view),
            Some(_) => last.orig_end,
        };
        (from < to).then_some((from, to))
    }

    /// The character, before folding, behind the view position `at`.
    pub(crate) fn source(&self, original: &str, at: usize) -> Option<char> {
        let unit = self.unit(at)?;
        match unit.source {
            Some(source) => Some(source),
            None => original.get(unit.orig + (at - unit.view)..)?.chars().next(),
        }
    }

    /// The view position of the character before `at`.
    pub(crate) fn before(&self, at: usize) -> Option<usize> {
        let previous = self.text.get(..at)?.chars().next_back()?;
        Some(at - previous.len_utf8())
    }

    /// What to read again to understand the decoded parts: the lines within
    /// `reach` bytes of each of them.
    pub(crate) fn passages(&self, reach: usize) -> Vec<std::ops::Range<usize>> {
        let text = self.text.as_str();
        let ends = self.units.iter().skip(1).map(|unit| unit.view);
        let mut passages: Vec<std::ops::Range<usize>> = Vec::new();
        for (unit, end) in self.units.iter().zip(ends.chain([text.len()])) {
            if !unit.decoded {
                continue;
            }
            let from = text.floor_char_boundary(unit.view.saturating_sub(reach));
            let to = text.ceil_char_boundary(end + reach);
            // A line longer than that is cut at a space.
            let break_in = |part: &str| part.find('\n').or_else(|| part.find(' '));
            let start = match from {
                0 => 0,
                _ => break_in(&text[from..unit.view]).map_or(from, |at| from + at + 1),
            };
            let last = |part: &str| part.rfind('\n').or_else(|| part.rfind(' '));
            let stop = match to == text.len() {
                true => to,
                false => last(&text[end..to]).map_or(to, |at| end + at),
            };
            match passages.last_mut() {
                Some(last) if start <= last.end + reach / 2 => last.end = last.end.max(stop),
                _ => passages.push(start..stop),
            }
        }
        passages
    }

    /// Whether anything between the two view positions, both included, was
    /// decoded.
    pub(crate) fn decoded_between(&self, from: usize, to: usize) -> bool {
        let first = self.units.partition_point(|unit| unit.view <= from);
        let last = self.units.partition_point(|unit| unit.view <= to);
        self.units[first.saturating_sub(1)..last]
            .iter()
            .any(|unit| unit.decoded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, decoding: Decoding, value: &str) -> Vec<String> {
        let Some(view) = View::folded(text, decoding) else {
            return Vec::new();
        };
        let folded = fold(value);
        view.text
            .match_indices(&folded)
            .filter_map(|(at, _)| view.range(at, at + folded.len()))
            .map(|(from, to)| text[from..to].to_owned())
            .collect()
    }

    #[test]
    fn folding_ignores_case_accents_and_invisible_characters() {
        assert_eq!(fold("Zoé LEBRUN"), "zoe lebrun");
        assert_eq!(fold("Zoe\u{301}\u{a0}Le\u{200b}brun"), "zoe lebrun");
        assert_eq!(fold("Œuvre\tSTRASSE"), "oeuvre strasse");
    }

    #[test]
    fn a_variant_maps_back_to_its_own_bytes() {
        let plain = |text: &str| found(text, Decoding::None, "Zoé Lebrun");
        assert_eq!(plain("x ZOE LEBRUN y"), ["ZOE LEBRUN"]);
        assert_eq!(plain("x Zoé\u{a0}Lebrun y"), ["Zoé\u{a0}Lebrun"]);
        assert_eq!(
            plain("Zoe\u{301} Le\u{200b}brun."),
            ["Zoe\u{301} Le\u{200b}brun"]
        );
        assert_eq!(plain("no one"), [""; 0]);
    }

    #[test]
    fn encoded_forms_map_back_to_the_whole_escape() {
        let value = "zoé@corp.example";
        assert_eq!(
            found(
                r#"{"m":"zo\u00e9\u0040corp.example"}"#,
                Decoding::Json,
                value
            ),
            [r"zo\u00e9\u0040corp.example"]
        );
        assert_eq!(
            found("?m=zo%C3%A9%40corp.example&x", Decoding::Percent, value),
            ["zo%C3%A9%40corp.example"]
        );
        assert_eq!(
            found("<p>zo&eacute;&#64;corp.example</p>", Decoding::Html, value),
            ["zo&eacute;&#64;corp.example"]
        );
        assert_eq!(
            found(r"a\ud83d\ude00b", Decoding::Json, "a😀b"),
            [r"a\ud83d\ude00b"]
        );
    }

    #[test]
    fn base64_text_is_read_and_maps_back_to_the_whole_run() {
        // "admin" and "p@ss word!" as a Kubernetes secret holds them.
        let text = "user: YWRtaW4=, pass: cEBzcyB3b3JkIQ==.";
        assert_eq!(found(text, Decoding::Base64, "admin"), ["YWRtaW4="]);
        assert_eq!(
            found(text, Decoding::Base64, "ss word"),
            ["cEBzcyB3b3JkIQ=="]
        );
        let view = View::decoded(text, Decoding::Base64).unwrap();
        assert_eq!(view.text, "user: admin, pass: p@ss word!.");
        // Words, identifiers and binary data are left alone.
        for text in ["password", "ABCDEFGH", "getValue", "/9j/4AAQSkZJRg=="] {
            assert!(View::decoded(text, Decoding::Base64).is_none(), "{text}");
        }
    }

    #[test]
    fn a_word_is_not_base64_by_chance() {
        for text in ["pouvez-vous lui demander", "Isabelle et Mireille"] {
            assert!(View::folded(text, Decoding::Base64).is_none(), "{text}");
        }
    }

    #[test]
    fn a_view_is_only_built_when_something_decodes() {
        assert!(View::folded("plain", Decoding::Json).is_none());
        assert!(View::folded(r"C:\dir %zz &nope;", Decoding::Percent).is_none());
        assert!(View::folded("100%", Decoding::Percent).is_none());
        assert!(View::folded("plain", Decoding::None).is_some());
    }
}
