//! What a spreadsheet cell shows. Numbers are written as Excel stores them,
//! dates as `2026-12-18`.

use std::collections::HashMap;

use crate::xml::{Element, Ns};

/// Number formats of the cell styles.
#[derive(Default)]
pub(crate) struct Styles {
    dates: Vec<Option<DateParts>>,
    /// The workbook counts days from 1904 instead of 1900.
    from_1904: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DateParts {
    date: bool,
    time: bool,
}

impl Styles {
    pub fn read(workbook: Option<&Element>, styles: Option<&Element>) -> Self {
        let from_1904 = workbook
            .and_then(|w| w.child("workbookPr"))
            .and_then(|p| p.attr("date1904"))
            .is_some_and(|v| v == "1" || v == "true");
        let Some(styles) = styles else {
            return Self {
                dates: Vec::new(),
                from_1904,
            };
        };
        let custom: HashMap<u32, &str> = styles
            .child("numFmts")
            .into_iter()
            .flat_map(Element::elements)
            .filter_map(|f| Some((f.attr("numFmtId")?.parse().ok()?, f.attr("formatCode")?)))
            .collect();
        let dates = styles
            .child("cellXfs")
            .into_iter()
            .flat_map(Element::elements)
            .map(|xf| {
                let id: u32 = xf.attr("numFmtId")?.parse().ok()?;
                match custom.get(&id) {
                    Some(code) => date_parts(code),
                    None => built_in(id),
                }
            })
            .collect();
        Self { dates, from_1904 }
    }
}

fn built_in(id: u32) -> Option<DateParts> {
    let (date, time) = match id {
        14..=17 | 27..=31 | 34..=36 | 50..=58 => (true, false),
        18..=21 | 32 | 33 | 45..=47 => (false, true),
        22 => (true, true),
        _ => return None,
    };
    Some(DateParts { date, time })
}

/// Reads a custom number format. Quoted text, escaped characters and colours
/// in brackets say nothing about dates.
fn date_parts(code: &str) -> Option<DateParts> {
    let mut parts = DateParts {
        date: false,
        time: false,
    };
    let mut has_month = false;
    let mut chars = code.split(';').next().unwrap_or_default().chars();
    while let Some(c) = chars.next() {
        match c.to_ascii_lowercase() {
            '"' => drop(chars.by_ref().find(|c| *c == '"')),
            '\\' | '_' | '*' => drop(chars.next()),
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                parts.time |= matches!(
                    inside.to_ascii_lowercase().as_str(),
                    "h" | "hh" | "m" | "mm" | "s" | "ss"
                );
            }
            'y' | 'd' => parts.date = true,
            'h' | 's' => parts.time = true,
            'm' => has_month = true,
            'g' | '0' | '#' | '?' if !parts.date && !parts.time => {
                // `General`, or digits first: a number.
                return None;
            }
            _ => {}
        }
    }
    parts.date |= has_month && !parts.time;
    (parts.date || parts.time).then_some(parts)
}

/// The value of a numeric cell as a person reads it.
pub(crate) fn show_number(raw: &str, style: usize, styles: &Styles) -> String {
    let raw = raw.trim();
    let Ok(value) = raw.parse::<f64>() else {
        return raw.to_owned();
    };
    if let Some(Some(parts)) = styles.dates.get(style) {
        if let Some(text) = show_date(value, *parts, styles.from_1904) {
            return text;
        }
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{value:.0}");
    }
    // Excel shows 15 digits: the rest is rounding noise.
    format!("{value:.14e}")
        .parse::<f64>()
        .map_or_else(|_| raw.to_owned(), |v| v.to_string())
}

fn show_date(value: f64, parts: DateParts, from_1904: bool) -> Option<String> {
    const LAST_DAY: f64 = 2_958_466.0; // 9999-12-31
    if !(0.0..LAST_DAY).contains(&value) {
        return None;
    }
    let mut days = value.floor() as i64;
    let mut seconds = ((value - value.floor()) * 86_400.0).round() as i64;
    if seconds == 86_400 {
        days += 1;
        seconds = 0;
    }
    let time = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    if !parts.date {
        return Some(time);
    }
    // Days from 1970-01-01. Excel believes that 1900-02-29 existed.
    let epoch = match (from_1904, days < 60) {
        (true, _) => -24_107,
        (false, true) => -25_568,
        (false, false) => -25_569,
    };
    let (year, month, day) = civil(days + epoch);
    let date = format!("{year:04}-{month:02}-{day:02}");
    Some(if parts.time {
        format!("{date} {time}")
    } else {
        date
    })
}

/// Date of a day counted from 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Text of a string item or of an inline string, without pronunciation.
pub(crate) fn rich_text(item: &Element) -> String {
    let mut text = String::new();
    for e in item.elements() {
        match e.local() {
            "t" => text.push_str(&e.text()),
            "r" => text.push_str(&rich_text(e)),
            _ => {}
        }
    }
    text
}

/// What a cell shows, formulas by their last result.
pub(crate) fn show(c: &Element, strings: &[String], styles: &Styles) -> String {
    let value = || c.child("v").map(Element::text).unwrap_or_default();
    match c.attr("t").unwrap_or("n") {
        "s" => {
            let index: Option<usize> = value().trim().parse().ok();
            index
                .and_then(|i| strings.get(i))
                .cloned()
                .unwrap_or_default()
        }
        "inlineStr" => c.child("is").map(rich_text).unwrap_or_default(),
        "b" => if value() == "1" { "TRUE" } else { "FALSE" }.to_owned(),
        "n" => {
            let value = value();
            if value.is_empty() {
                return value;
            }
            let style = c.attr("s").and_then(|s| s.parse().ok()).unwrap_or(0);
            show_number(&value, style, styles)
        }
        _ => value(),
    }
}

/// Column of a reference such as `AB12`, from 0.
pub(crate) fn column(reference: &str) -> Option<usize> {
    let letters = reference
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .take(4);
    let number = letters.fold(0, |n, b| {
        n * 26 + usize::from(b.to_ascii_uppercase() - b'A') + 1
    });
    number.checked_sub(1).filter(|c| *c < 16_384)
}

/// Strings shared by the cells of a workbook.
pub(crate) fn shared_strings(part: Option<&Element>) -> Vec<String> {
    part.into_iter()
        .flat_map(Element::elements)
        .filter(|e| e.is(Ns::Sheet, "si"))
        .map(rich_text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_dates_read_like_in_excel() {
        let part = |date, time| Some(DateParts { date, time });
        let styles = Styles {
            dates: vec![None, part(true, false), part(true, true), part(false, true)],
            from_1904: false,
        };
        let cases = [
            ("612345678", 0, "612345678"),
            ("0.30000000000000004", 0, "0.3"),
            ("1E+3", 0, "1000"),
            ("-12.5", 0, "-12.5"),
            ("29292", 1, "1980-03-12"),
            ("46374.5", 2, "2026-12-18 12:00:00"),
            ("1", 1, "1900-01-01"),
            ("59", 1, "1900-02-28"),
            ("61", 1, "1900-03-01"),
            ("0.75", 3, "18:00:00"),
            ("-5", 1, "-5"),
            ("12", 99, "12"),
            ("n/a", 0, "n/a"),
        ];
        for (raw, style, expected) in cases {
            assert_eq!(show_number(raw, style, &styles), expected, "{raw}");
        }
        let mac = Styles {
            dates: vec![part(true, false)],
            from_1904: true,
        };
        assert_eq!(show_number("0", 0, &mac), "1904-01-01");
    }

    #[test]
    fn date_formats_are_told_from_numbers() {
        for date in [
            "dd/mm/yyyy",
            "[$-40C]d mmmm yyyy;@",
            "yyyy\\-mm",
            "mmm",
            "hh:mm",
            "[h]:mm",
        ] {
            assert!(date_parts(date).is_some(), "{date}");
        }
        for number in [
            "General",
            "0.00",
            "# ##0 \"days\"",
            "[Red]0",
            "\"d\"0",
            "@",
            "0%",
        ] {
            assert!(date_parts(number).is_none(), "{number}");
        }
        assert_eq!(
            date_parts("mm:ss"),
            Some(DateParts {
                date: false,
                time: true
            })
        );
    }

    #[test]
    fn columns_are_counted_from_zero() {
        assert_eq!(column("A1"), Some(0));
        assert_eq!(column("AB12"), Some(27));
        assert_eq!(column("XFD1"), Some(16_383));
        assert_eq!(column("XFE1"), None);
        assert_eq!(column("12"), None);
    }
}
