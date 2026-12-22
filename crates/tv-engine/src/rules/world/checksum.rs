//! Check digits of identifiers used outside France.
//!
//! Algorithms follow python-stdnum (<https://arthurdejong.org/python-stdnum/>)
//! and the official notices cited in `docs/detection-countries.md`.

use crate::checksum::{digits, luhn};

fn number(digits: &[u32]) -> u32 {
    digits.iter().fold(0, |n, d| n * 10 + d)
}

fn weighted(digits: &[u32], weights: &[u32]) -> u32 {
    digits.iter().zip(weights).map(|(d, w)| d * w).sum()
}

/// Year in two digits, month and day.
fn is_date(digits: &[u32]) -> bool {
    matches!(digits[0] * 10 + digits[1], 1..=12) && matches!(digits[2] * 10 + digits[3], 1..=31)
}

/// Belgian company number: 97 minus the remainder of the first eight digits.
pub(super) fn belgian_company(text: &str) -> bool {
    let d = digits(text);
    d.len() == 10 && d[0] <= 1 && 97 - number(&d[..8]) % 97 == number(&d[8..])
}

/// Belgian identity card: the first ten digits modulo 97, 97 instead of 0.
pub(super) fn belgian_card(text: &str) -> bool {
    let d = digits(text);
    if d.len() != 12 {
        return false;
    }
    let remainder = d[..10].iter().fold(0, |r, d| (r * 10 + d) % 97);
    number(&d[10..]) == if remainder == 0 { 97 } else { remainder }
}

/// Luxembourg matricule: birth date, then a Luhn digit at the twelfth place.
pub(super) fn luxembourg_matricule(text: &str) -> bool {
    let d = digits(text);
    d.len() == 13 && matches!(number(&d[..2]), 18..=20) && is_date(&d[4..8]) && luhn(&d[..12])
}

pub(super) fn luxembourg_vat(text: &str) -> bool {
    let d = digits(text);
    d.len() == 8 && number(&d[..6]) % 89 == number(&d[6..])
}

pub(super) fn canadian_sin(text: &str) -> bool {
    let d = digits(text);
    d.len() == 9 && d[0] != 8 && luhn(&d)
}

/// Quebec health card: the month is raised by 50 for women.
pub(super) fn ramq(text: &str) -> bool {
    let d = digits(text);
    d.len() == 8
        && matches!(d[2] * 10 + d[3], 1..=12 | 51..=62)
        && matches!(d[4] * 10 + d[5], 1..=31 | 41..=71)
}

/// British NHS number, modulo 11.
pub(super) fn nhs(text: &str) -> bool {
    let d = digits(text);
    d.len() == 10
        && d.iter().any(|x| *x != d[0])
        && (11 - weighted(&d, &[10, 9, 8, 7, 6, 5, 4, 3, 2]) % 11) % 11 == d[9]
}

/// Irish PPS number: the first letter is the weighted sum modulo 23.
pub(super) fn pps(text: &str) -> bool {
    let d = digits(text);
    let letters: Vec<u32> = text
        .trim_start_matches("IE")
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| u32::from(c.to_ascii_uppercase()) - 64)
        .collect();
    if d.len() != 7 || letters.is_empty() {
        return false;
    }
    let second = match letters.get(1) {
        // W was a suffix without value before 2013.
        None | Some(23) => 0,
        Some(letter) => letter * 9,
    };
    (weighted(&d, &[8, 7, 6, 5, 4, 3, 2]) + second) % 23 == letters[0] % 23
}

/// Australian business number: one less on the first digit, modulo 89.
pub(super) fn australian_abn(text: &str) -> bool {
    let d = digits(text);
    d.len() == 11
        && d[0] > 0
        && (weighted(&d, &[10, 1, 3, 5, 7, 9, 11, 13, 15, 17, 19]) - 10).is_multiple_of(89)
}

pub(super) fn australian_medicare(text: &str) -> bool {
    let d = digits(text);
    d.len() >= 10
        && matches!(d[0], 2..=6)
        && weighted(&d[..8], &[1, 3, 7, 9, 1, 3, 7, 9]) % 10 == d[8]
}

/// New Zealand IRD number: a second set of weights when the first gives 10.
pub(super) fn new_zealand_ird(text: &str) -> bool {
    let mut d = digits(text);
    if d.len() == 8 {
        d.insert(0, 0);
    }
    if d.len() != 9 {
        return false;
    }
    let key = |weights| (11 - weighted(&d[..8], weights) % 11) % 11;
    let key = match key(&[3, 2, 7, 6, 5, 4, 3, 2]) {
        10 => key(&[7, 4, 3, 2, 5, 2, 7, 6]),
        key => key,
    };
    key == d[8]
}

/// South African identity number: birth date, citizenship, Luhn digit.
pub(super) fn south_african_id(text: &str) -> bool {
    let d = digits(text);
    d.len() == 13 && is_date(&d[2..6]) && d[10] <= 2 && luhn(&d)
}

/// Verhoeff digit, used by Aadhaar numbers.
pub(super) fn aadhaar(text: &str) -> bool {
    const PERMUTE: [usize; 10] = [1, 5, 7, 6, 2, 8, 3, 0, 9, 4];
    let d = digits(text);
    if d.len() != 12 || d[0] < 2 {
        return false;
    }
    let mut check = 0;
    for (position, digit) in d.iter().rev().enumerate() {
        let mut value = *digit as usize;
        for _ in 0..position % 8 {
            value = PERMUTE[value];
        }
        check = dihedral(check, value);
    }
    check == 0
}

/// Product in the group of symmetries of a pentagon.
fn dihedral(a: usize, b: usize) -> usize {
    match (a < 5, b < 5) {
        (true, true) => (a + b) % 5,
        (true, false) => 5 + (a + b - 5) % 5,
        (false, true) => 5 + (a - 5 + 5 - b) % 5,
        (false, false) => (a + 5 - b) % 5,
    }
}

/// Singapore NRIC and FIN.
pub(super) fn nric(text: &str) -> bool {
    let d = digits(text);
    let upper = text.to_uppercase();
    let (Some(first), Some(last)) = (upper.chars().next(), upper.chars().last()) else {
        return false;
    };
    if d.len() != 7 {
        return false;
    }
    let sum = weighted(&d, &[2, 7, 6, 5, 4, 3, 2]);
    let (letters, shift) = match first {
        'S' => (b"JZIHGFEDCBA", 0),
        'T' => (b"JZIHGFEDCBA", 4),
        'F' => (b"XWUTRQPNMLK", 0),
        'G' => (b"XWUTRQPNMLK", 4),
        'M' => (b"KLJNPQRTUWX", 3),
        _ => return false,
    };
    char::from(letters[((sum + shift) % 11) as usize]) == last
        || first == 'M' && char::from(letters[10 - ((sum + shift) % 11) as usize]) == last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_examples_pass_and_altered_ones_fail() {
        for (check, good, bad) in [
            (
                belgian_company as fn(&str) -> bool,
                "0403.170.701",
                "0403.170.702",
            ),
            (luxembourg_matricule, "1893120105732", "1893120105742"),
            (luxembourg_vat, "LU15027442", "LU15027443"),
            (canadian_sin, "046 454 286", "046 454 287"),
            (ramq, "TREM 8001 1512", "TREM 8013 1512"),
            (nhs, "943 476 5919", "943 476 5918"),
            (pps, "1234567T", "1234567U"),
            (pps, "1234567FA", "1234567GA"),
            (australian_abn, "83 914 571 673", "83 914 571 674"),
            (new_zealand_ird, "49-091-850", "49-091-851"),
            (south_african_id, "8001015009087", "8001015009088"),
            (aadhaar, "2341 2341 2346", "2341 2341 2347"),
            (nric, "S1234567D", "S1234567E"),
        ] {
            assert!(check(good), "{good}");
            assert!(!check(bad), "{bad}");
        }
    }
}
