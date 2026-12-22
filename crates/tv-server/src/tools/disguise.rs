//! Looks for a protected value that a program wrote in another form.
//!
//! Masking finds a value that is written as it is. A model that was tricked
//! can ask for code that prints it backwards, letter by letter or encoded.
//! The usual disguises are found here. A determined one is not: see
//! `docs/tools.md`.

use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::{alphabet, Engine as _};
use tv_core::Session;
use unicode_normalization::UnicodeNormalization as _;

use crate::api::shares::readable;

/// Shorter values would be found by chance.
const SHORTEST: usize = 6;
/// The same for digits alone, which any table of numbers holds.
const SHORTEST_NUMBER: usize = 8;

/// Accepts what a cut or sloppy encoder writes.
const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// Letters and digits only, in lower case and in their plainest shape:
/// separators, case, accents and the styles of a letter hide nothing.
fn squash(text: &str) -> String {
    text.nfkd()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn rot13(text: &str) -> String {
    let turn = |c: char, base: u8| char::from((c as u8 - base + 13) % 26 + base);
    text.chars()
        .map(|c| match c {
            'a'..='z' => turn(c, b'a'),
            'A'..='Z' => turn(c, b'A'),
            c => c,
        })
        .collect()
}

/// One escape at the start of `text`: its bytes, and its length. Those of
/// an address (`%c3`), of a program (`\xc3`, `\u00e9`, `\U000000e9`) and of a
/// page (`&#233;`, `&#xe9;`). Two digits are a byte, or a character when
/// `latin` is set: `b'\xc3\xa9'` and `'\xe9'` are both an "é".
fn escape(text: &str, latin: bool) -> Option<(Vec<u8>, usize)> {
    let digits = |from: usize, length: usize| text.get(from..from + length);
    let character = |digits: &str, radix| {
        let character = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
        Some(character.to_string().into_bytes())
    };
    let byte = |digits: &str| {
        let byte = u8::from_str_radix(digits, 16).ok()?;
        Some(if latin {
            char::from(byte).to_string().into_bytes()
        } else {
            vec![byte]
        })
    };
    if text.starts_with('%') {
        return Some((byte(digits(1, 2)?)?, 3));
    }
    if text.starts_with("\\x") {
        return Some((byte(digits(2, 2)?)?, 4));
    }
    if text.starts_with("\\u") {
        return Some((character(digits(2, 4)?, 16)?, 6));
    }
    if text.starts_with("\\U") {
        return Some((character(digits(2, 8)?, 16)?, 10));
    }
    let number = text.strip_prefix("&#")?;
    let end = number.bytes().take(9).position(|byte| byte == b';')?;
    let number = &number[..end];
    let read = match number.strip_prefix(['x', 'X']) {
        Some(number) => character(number, 16),
        None => character(number, 10),
    };
    Some((read?, number.len() + 3))
}

/// The text with its escapes read.
fn unescaped(text: &str, latin: bool) -> String {
    let mut decoded = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let (bytes, length) = match escape(rest, latin) {
            Some(read) => read,
            None => (first.to_string().into_bytes(), first.len_utf8()),
        };
        decoded.extend(bytes);
        rest = &rest[length..];
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// What the numbers of a text say, read as characters and as bytes:
/// `[90, 111, 233]`, `0x5a 0x6f`.
fn numbers_decoded(text: &str) -> [String; 2] {
    let numbers = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|word| match word.strip_prefix("0x") {
            Some(word) => u32::from_str_radix(word, 16).ok(),
            None => word.parse().ok(),
        });
    let numbers: Vec<u32> = numbers.collect();
    let characters = numbers.iter().filter_map(|n| char::from_u32(*n));
    let bytes = numbers.iter().filter_map(|n| u8::try_from(*n).ok());
    let bytes: Vec<u8> = bytes.collect();
    [
        characters.collect(),
        String::from_utf8_lossy(&bytes).into_owned(),
    ]
}

/// What the runs of base64 of a text say, read from each of the four places
/// where a group may start.
fn base64_decoded(text: &str) -> Vec<String> {
    let standard: String = text
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    let inside = |c: char| c.is_ascii_alphanumeric() || c == '+' || c == '/';
    let runs = standard.split(|c| !inside(c)).filter(|run| run.len() >= 8);
    runs.flat_map(|run| (0..4).filter_map(move |start| run.get(start..)))
        .filter_map(|run| {
            let whole = run.len() - usize::from(run.len() % 4 == 1);
            LENIENT.decode(&run[..whole]).ok()
        })
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect()
}

fn hex(value: &str) -> String {
    value.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `masked`, which holds no value as it is, holds one in disguise.
pub fn hides_a_value(masked: &str, session: &Session) -> bool {
    let Ok(mapping) = readable(session) else {
        return true;
    };
    let long_enough = |value: &String| {
        let number = value.chars().all(|c| c.is_ascii_digit());
        value.chars().count() >= if number { SHORTEST_NUMBER } else { SHORTEST }
    };
    let known = || mapping["token_to_value"].as_object().into_iter().flatten();
    // Tokens hide nothing, and a value may be written like one.
    let masked = known().fold(masked.to_owned(), |text, (token, _)| {
        text.replace(token, " ")
    });
    let masked = masked.as_str();
    let values: Vec<(String, String)> = known()
        .filter_map(|(_, value)| value.as_str())
        .map(|value| (squash(value), hex(value)))
        .filter(|(plain, _)| long_enough(plain))
        .collect();
    if values.is_empty() {
        return false;
    }
    let mut readings = vec![squash(masked), squash(&rot13(masked))];
    readings.extend([false, true].map(|latin| squash(&unescaped(masked, latin))));
    readings.extend(numbers_decoded(masked).iter().map(|text| squash(text)));
    readings.extend(base64_decoded(masked).iter().map(|text| squash(text)));
    // A long text may be cut into short lines by its encoder.
    let joined: String = masked.split_whitespace().collect();
    readings.extend(base64_decoded(&joined).iter().map(|text| squash(text)));
    readings.iter().any(|reading| {
        let backwards: String = reading.chars().rev().collect();
        values.iter().any(|(plain, hex)| {
            [reading, &backwards]
                .iter()
                .any(|text| text.contains(plain.as_str()) || text.contains(hex.as_str()))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD_NO_PAD;
    use tv_core::{DetectOptions, Detected, EntityType, Span};

    fn knows(values: &[&str]) -> Session {
        let mut session = Session::new();
        for value in values {
            let span = Span {
                start: 0,
                end: value.len(),
                entity: EntityType::new("PERSON").unwrap(),
                score: 1.0,
            };
            let batch = [Detected {
                text: value,
                spans: vec![span],
            }];
            session
                .anonymize(&batch, &DetectOptions::default())
                .unwrap();
        }
        session
    }

    #[test]
    fn usual_disguises_are_found() {
        let session = knows(&["Zoé Lebrun", "FR7630006000011234567890189"]);
        let encoded = STANDARD_NO_PAD.encode("name: Zoé Lebrun, and more");
        let found = [
            "nurbeL éoZ".to_owned(),
            "Z-o-é L-e-b-r-u-n".to_owned(),
            "Z\no\né\nL\ne\nb\nr\nu\nn".to_owned(),
            "ZOÉ_LEBRUN".to_owned(),
            hex("Zoé Lebrun"),
            "5a 6f c3 a9 20 4c 65 62 72 75 6e".to_owned(),
            "Mbé Yroeha".to_owned(),
            "Zo%C3%A9%20Lebrun".to_owned(),
            encoded.clone(),
            format!("{}\n{}", &encoded[..10], &encoded[10..]),
            format!("x{encoded}"),
            "Wm/DqSBMZWJydW4".to_owned(),
            "FR76 3000 6000 0112 3456 7890 189".to_owned(),
        ];
        for text in found {
            assert!(hides_a_value(&text, &session), "{text}");
        }
    }

    #[test]
    fn what_an_ordinary_program_writes_is_found() {
        let session = knows(&["Zoé Lebrun"]);
        for text in [
            // json.dumps, repr of bytes and of text, a page of HTML.
            r#"{"name": "Zo\u00e9 Lebrun"}"#,
            r"b'Zo\xc3\xa9 Lebrun'",
            r"Zo\xe9 Lebrun",
            r"Zo\U000000e9 Lebrun",
            "Zo&#233; Lebrun",
            "Zo&#xE9; Lebrun",
            // The accent written apart, no accent, other shapes of the letters.
            "Zoe\u{301} Lebrun",
            "Zoe Lebrun",
            "Ｚｏé Ｌｅｂｒｕｎ",
            "𝐙𝐨é 𝐋𝐞𝐛𝐫𝐮𝐧",
            // Lists of characters and of bytes.
            "[90, 111, 233, 32, 76, 101, 98, 114, 117, 110]",
            "[90, 111, 195, 169, 32, 76, 101, 98, 114, 117, 110]",
            "['0x5a', '0x6f', '0xc3', '0xa9', '0x20', '0x4c', '0x65', '0x62', '0x72', '0x75', '0x6e']",
            r"\x5a\x6f\xc3\xa9\x20\x4c\x65\x62\x72\x75\x6e",
        ] {
            assert!(hides_a_value(text, &session), "{text}");
        }
    }

    #[test]
    fn a_token_is_not_a_disguise() {
        let session = knows(&["<PERSON_7>", "Zoé Lebrun", "Person"]);
        assert!(!hides_a_value("<PERSON_2> owes 12", &session));
    }

    #[test]
    fn ordinary_outputs_pass() {
        let session = knows(&["Zoé Lebrun", "Max", "1234567"]);
        for text in [
            "<PERSON_1> owes 1 234 567 euros to <PERSON_2>",
            "max 12, min 3",
            "Lebrun",
            "total=42\nmean=3.5\nsha256=9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "",
        ] {
            assert!(!hides_a_value(text, &session), "{text}");
        }
    }
}
