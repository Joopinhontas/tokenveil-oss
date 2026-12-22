//! Check digits of cards, bank accounts and national identifiers.

/// The digits of `text`, ignoring everything else.
pub(crate) fn digits(text: &str) -> Vec<u32> {
    text.chars().filter_map(|c| c.to_digit(10)).collect()
}

fn number(digits: &[u32]) -> u64 {
    digits.iter().fold(0, |n, d| n * 10 + u64::from(*d))
}

pub(crate) fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| match i % 2 {
            0 => *d,
            _ => (d * 2) / 10 + (d * 2) % 10,
        })
        .sum();
    digits.iter().any(|d| *d != 0) && sum.is_multiple_of(10)
}

/// ISO 7064 mod 97-10, as used by IBAN.
pub(crate) fn iban(text: &str) -> bool {
    let compact: Vec<char> = text.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if !(15..=34).contains(&compact.len()) {
        return false;
    }
    let mut remainder = 0;
    for c in compact[4..].iter().chain(&compact[..4]) {
        let Some(value) = c.to_digit(36) else {
            return false;
        };
        remainder = (remainder * if value > 9 { 100 } else { 10 } + value) % 97;
    }
    remainder == 1
}

/// French social security number with its key. Corsica uses 2A and 2B.
pub(crate) fn nir(text: &str) -> bool {
    let upper = text.to_uppercase();
    let (department, shift) = match () {
        () if upper.contains("2A") => ("2A", 1_000_000),
        () if upper.contains("2B") => ("2B", 2_000_000),
        () => ("", 0),
    };
    let plain = if department.is_empty() {
        upper
    } else {
        upper.replacen(department, "20", 1)
    };
    let digits = digits(&plain);
    if digits.len() != 15 || !matches!(digits[0], 1..=4 | 7 | 8) {
        return false;
    }
    let month = number(&digits[3..5]);
    let valid_month = matches!(month, 1..=12 | 20 | 30..=42 | 50..=99);
    valid_month && 97 - (number(&digits[..13]) - shift) % 97 == number(&digits[13..])
}

/// Belgian national register number, born before or after 2000.
pub(crate) fn belgian_register(digits: &[u32]) -> bool {
    if digits.len() != 11 {
        return false;
    }
    let (body, key) = (number(&digits[..9]), number(&digits[9..]));
    key == 97 - body % 97 || key == 97 - (2_000_000_000 + body) % 97
}

/// Spanish DNI and NIE: the letter is the number modulo 23.
pub(crate) fn spanish_dni(text: &str) -> bool {
    const LETTERS: &[u8; 23] = b"TRWAGMYFPDXBNJZSQVHLCKE";
    let compact: String = text.chars().filter(char::is_ascii_alphanumeric).collect();
    let compact = compact.to_uppercase();
    let Some((body, letter)) = compact.split_at_checked(8) else {
        return false;
    };
    let body = body.replace('X', "0").replace('Y', "1").replace('Z', "2");
    body.parse::<usize>()
        .is_ok_and(|n| letter.as_bytes() == [LETTERS[n % 23]])
}

/// EAN-13 key, used by the Swiss AHV number.
pub(crate) fn ean13(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { *d } else { d * 3 })
        .sum();
    digits.len() == 13 && sum.is_multiple_of(10)
}

/// Italian codice fiscale: the last letter checks the 15 others.
pub(crate) fn codice_fiscale(text: &str) -> bool {
    const ODD: [u32; 36] = [
        1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 2, 4, 18, 20, 11, 3,
        6, 8, 12, 14, 16, 10, 22, 25, 24, 23,
    ];
    let values: Vec<u32> = text.chars().filter_map(|c| c.to_digit(36)).collect();
    if values.len() != 16 {
        return false;
    }
    let sum: u32 = values[..15]
        .iter()
        .enumerate()
        .map(|(i, v)| match i % 2 {
            0 => ODD[*v as usize],
            _ if *v > 9 => v - 10,
            _ => *v,
        })
        .sum();
    values[15] == 10 + sum % 26
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_numbers_pass_and_altered_ones_fail() {
        assert!(luhn(&digits("4242 4242 4242 4242")));
        assert!(!luhn(&digits("4242 4242 4242 4241")));
        assert!(!luhn(&digits("0000 0000 0000 0000")));
        assert!(iban("FR14 2004 1010 0505 0001 3M02 606"));
        assert!(iban("GB82 WEST 1234 5698 7654 32"));
        assert!(!iban("GB82 WEST 1234 5698 7654 33"));
        assert!(nir("2 55 08 14 168 025 38"));
        assert!(!nir("2 55 08 14 168 025 39"));
        assert!(!nir("2 55 00 14 168 025 38"));
        assert!(belgian_register(&digits("85.07.30-033.28")));
        assert!(!belgian_register(&digits("85.07.30-033.29")));
        assert!(spanish_dni("12345678Z") && spanish_dni("X1234567L"));
        assert!(!spanish_dni("12345678A"));
        assert!(ean13(&digits("756.9217.0769.85")));
        assert!(!ean13(&digits("756.9217.0769.84")));
        assert!(codice_fiscale("RSSMRA85T10A562S"));
        assert!(!codice_fiscale("RSSMRA85T10A562T"));
    }
}
