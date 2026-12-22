//! What the cells of a column say of each other.
//!
//! A table holds one kind of value per column. When the models see a name in
//! most rows, the rows where they do not are names too; when a code of one row
//! is masked, a code written the same way in the next row is one as well.

use std::ops::Range;

use crate::cover::Cover;
use crate::generic::{is_country, is_surname_word};
use crate::keys::is_shared_account;
use crate::lexicon::{is_family, is_given};
use crate::names::TECHNOLOGY;
use crate::scan::Finding;
use crate::words::is_in_dictionary;

const SEPARATORS: [char; 6] = [';', '\t', '|', '~', '^', ','];
/// Longest line read as a row, in bytes.
const ROW: usize = 1000;

/// Cells that hold a value like the ones found in their column.
pub(crate) fn complete(text: &str, findings: &[Finding]) -> Vec<Finding> {
    let cover = Cover::new(findings.iter().map(|f| f.range.clone()));
    let mut sorted: Vec<&Finding> = findings.iter().collect();
    sorted.sort_by_key(|f| f.range.start);
    let mut found = Vec::new();
    let mut rows: Vec<Vec<&str>> = Vec::new();
    let mut table: Option<(char, usize)> = None;
    for line in text.lines().chain(std::iter::once("")) {
        if let Some((separator, count)) = table {
            let row = cells(line, separator);
            if row.len() == count {
                rows.push(row);
                continue;
            }
            if rows.len() >= 2 {
                for column in 0..count {
                    column_findings(text, &rows, column, &sorted, &cover, &mut found);
                }
            }
        }
        rows.clear();
        table = SEPARATORS
            .iter()
            .filter(|_| line.len() < ROW)
            .map(|separator| (*separator, cells(line, *separator).len()))
            // A comma makes a sentence before it makes a table.
            .find(|(separator, count)| *count >= if *separator == ',' { 3 } else { 2 });
        if let Some((separator, _)) = table {
            rows.push(cells(line, separator));
        }
    }
    lists(text, &sorted, &cover, &mut found);
    siblings(text, &sorted, &cover, &mut found);
    found
}

/// Lines of one cell under each other: names, or the codes of a set.
fn lists(text: &str, sorted: &[&Finding], cover: &Cover, found: &mut Vec<Finding>) {
    let mut rows: Vec<Vec<&str>> = Vec::new();
    for line in text.lines().chain(std::iter::once("")) {
        let cell = line
            .trim_start_matches(['-', '*', '•', ' ', '\t'])
            .trim_end();
        let open = cell.ends_with([',', ':', ';', '.']);
        if !cell.is_empty() && cell.len() <= 40 && !open {
            rows.push(vec![cell]);
            continue;
        }
        if rows.len() >= 3 {
            column_findings(text, &rows, 0, sorted, cover, found);
            let first = rows[0][0];
            if is_spare_code(first) && rows.iter().all(|row| form(row[0]) == form(first)) {
                found.extend(rows.iter().map(|row| {
                    let start = row[0].as_ptr() as usize - text.as_ptr() as usize;
                    Finding {
                        range: start..start + row[0].len(),
                        entity: "API_SECRET",
                        score: 0.4,
                    }
                }));
            }
        }
        rows.clear();
    }
}

/// `4417-kvxt`, one of the codes given once to enter without a telephone.
fn is_spare_code(value: &str) -> bool {
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let letters = value
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|part| part.len() >= 3 && !is_in_dictionary(&part.to_lowercase()));
    (8..=24).contains(&value.len())
        && digits >= 2
        && letters
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `"PK-20.4", "PK-20.5"` and "KLNT-4417 or KLNT-882": what is written right
/// next to a number and in the same form is one too.
fn siblings(text: &str, sorted: &[&Finding], cover: &Cover, found: &mut Vec<Finding>) {
    let code = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    let link = |between: &str| {
        let bare = between.replace(['"', '\''], "");
        matches!(
            bare.as_str(),
            ", " | "," | " or " | " and " | " et " | " ou " | " / " | "; "
        )
    };
    let series = |value: &str| {
        let letters: String = value.chars().take_while(char::is_ascii_uppercase).collect();
        (letters.len() >= 2 && value.bytes().filter(u8::is_ascii_digit).count() >= 3)
            .then_some(letters)
    };
    for finding in sorted.iter().filter(|f| f.entity == "CUSTOMER_REF") {
        let Some(known) = series(&text[finding.range.clone()]) else {
            continue;
        };
        let end = finding.range.end;
        let next = text[end..]
            .char_indices()
            .take(8)
            .find(|(at, c)| c.is_ascii_uppercase() && link(&text[end..end + at]));
        let before = &text[..finding.range.start];
        let last = before
            .char_indices()
            .rev()
            .take(8)
            .find(|(at, c)| c.is_ascii_digit() && link(&before[at + 1..]));
        let after = next.map(|(at, _)| {
            let rest = &text[end + at..];
            let length = rest.find(|c| !code(c)).unwrap_or(rest.len());
            end + at..end + at + rest[..length].trim_end_matches(['.', '-']).len()
        });
        let left = last.map(|(at, _)| {
            let start = before[..=at].rfind(|c| !code(c)).map_or(0, |i| {
                i + before[i..].chars().next().map_or(1, char::len_utf8)
            });
            start..at + 1
        });
        for range in after.into_iter().chain(left) {
            if !cover.touches(&range) && series(&text[range.clone()]).as_ref() == Some(&known) {
                found.push(Finding {
                    range,
                    entity: "CUSTOMER_REF",
                    score: 0.4,
                });
            }
        }
    }
}

/// Cells of a row, without quotes nor the spaces around.
fn cells(line: &str, separator: char) -> Vec<&str> {
    let mut quoted = false;
    line.split(move |c: char| {
        quoted ^= c == '"';
        c == separator && !quoted
    })
    .map(|cell| cell.trim().trim_matches(['"', '\'', '*']))
    .collect()
}

fn column_findings(
    text: &str,
    rows: &[Vec<&str>],
    column: usize,
    sorted: &[&Finding],
    cover: &Cover,
    found: &mut Vec<Finding>,
) {
    let (mut names, mut codes, mut open) = (0, Vec::new(), Vec::new());
    for (row, cells) in rows.iter().enumerate() {
        let Some(cell) = cells.get(column).filter(|cell| !cell.is_empty()) else {
            continue;
        };
        let start = cell.as_ptr() as usize - text.as_ptr() as usize;
        let place = start..start + cell.len();
        if !cover.touches(&place) {
            open.push((row, *cell, place));
            continue;
        }
        match kind(&place, sorted) {
            Some("PERSON") => names += 1,
            Some("LOCATION" | "ORGANIZATION" | "TRANSACTION_AMOUNT") | None => {}
            Some(entity) => codes.push((form(cell), entity)),
        }
    }
    for (row, cell, range) in open {
        // Names are the rule of the column, not an accident in a sentence.
        let name = names >= 1
            && 3 * names + 1 >= rows.len()
            && is_name(cell, row == 0 && rows[0].len() > 1)
            && (rows[0].len() > 1
                || cell
                    .split(' ')
                    .all(|word| word.starts_with(char::is_uppercase)));
        let numbered = cell.len() >= 5 && cell.bytes().filter(u8::is_ascii_digit).count() >= 3;
        let code = codes
            .iter()
            .find(|(known, _)| numbered && *known == form(cell));
        let entity = match (name, code) {
            (true, _) => "PERSON",
            (_, Some((_, entity))) => entity,
            _ => continue,
        };
        found.push(Finding {
            range,
            entity,
            score: 0.4,
        });
    }
}

/// Category of the finding that fills a cell.
fn kind(place: &Range<usize>, sorted: &[&Finding]) -> Option<&'static str> {
    let from = sorted.partition_point(|f| f.range.start < place.start);
    sorted[from..]
        .iter()
        .take_while(|f| f.range.start == place.start)
        // "Dov" of "Dov ben-Ari"
        .find(|f| f.range.end == place.end || f.entity == "PERSON" && f.range.end < place.end)
        .map(|f| f.entity)
}

/// `4471 203 886 VK` as `9999 999 999 AA`.
fn form(cell: &str) -> String {
    cell.chars()
        .map(|c| match c {
            '0'..='9' => '9',
            c if c.is_uppercase() => 'A',
            c if c.is_lowercase() => 'a',
            c => c,
        })
        .collect()
}

/// Cells that say that there is nobody.
#[rustfmt::skip]
const NOBODY: &[&str] = &["name", "nom", "prénom", "prenom", "patient", "client", "customer", "contact", "total", "none", "null", "nan", "vacant", "vide", "libre", "yes", "no", "oui", "non", "tbd", "n/a"];

fn is_name(cell: &str, first: bool) -> bool {
    let words: Vec<&str> = cell
        .split([' ', ',', '-', '\'', '’', '.'])
        .filter(|word| !word.is_empty())
        .collect();
    let known =
        |word: &&str| is_given(word) || is_family(word) || is_surname_word(&word.to_lowercase());
    let unknown = |word: &&str| !is_in_dictionary(&word.to_lowercase());
    let lower = cell.to_lowercase();
    (1..=5).contains(&words.len())
        && cell
            .chars()
            .all(|c| c.is_alphabetic() || " ,-'’.".contains(c))
        && words
            .iter()
            .all(|word| known(word) || unknown(word) || word.chars().count() <= 3)
        && words
            .iter()
            .any(|word| word.chars().count() >= 2 && (unknown(word) || known(word)))
        && !is_country(cell)
        && !words
            .iter()
            .any(|word| NOBODY.contains(&word.to_lowercase().as_str()))
        // The titles of the columns are words.
        && (!first || words.iter().any(unknown))
        && !is_shared_account(&lower)
        && !TECHNOLOGY.contains(&lower.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'t>(text: &'t str, hits: &[&str], entity: &'static str) -> Vec<&'t str> {
        let findings: Vec<Finding> = hits
            .iter()
            .map(|hit| {
                let at = text.find(hit).unwrap();
                Finding {
                    range: at..at + hit.len(),
                    entity,
                    score: 0.9,
                }
            })
            .collect();
        complete(text, &findings)
            .into_iter()
            .map(|f| &text[f.range])
            .collect()
    }

    #[test]
    fn a_column_of_names_is_whole() {
        let text =
            "nom;prenom;poste\nmarchetti;lucia;cariste\nle goff;erwan;cariste\ndiabaté;moussa;cariste";
        assert_eq!(
            found(text, &["marchetti", "diabaté"], "PERSON"),
            ["le goff"]
        );
        let text = "Patient~Room\nBEAULIEU, Anne~312B\nOYELOWO, Tunde~314A";
        assert_eq!(
            found(text, &["BEAULIEU, Anne"], "PERSON"),
            ["OYELOWO, Tunde"]
        );
        let text = "Name,Job,Age\nPriya,nurse,3\nvacant,cook,5";
        assert_eq!(found(text, &["Priya"], "PERSON"), [""; 0]);
    }

    #[test]
    fn codes_written_alike_go_together() {
        let text = "a|K4471 X\nb|K5512 Y\nc|soon";
        assert_eq!(found(text, &["K4471 X"], "CUSTOMER_REF"), ["K5512 Y"]);
    }
}
