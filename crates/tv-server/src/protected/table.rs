//! What people paste: a name on each line, or a few columns from a
//! spreadsheet with any of the usual separators.

use super::{both_orders, folded};

const NAMES: &[&str] = &[
    "nom",
    "name",
    "client",
    "clients",
    "customer",
    "company",
    "terme",
    "term",
    "terms",
    "societe",
    "raison sociale",
    "entreprise",
    "organisation",
    "organization",
    "account",
    "compte",
    "projet",
    "project",
    "site",
    "domaine",
    "domain",
    "libelle",
    "designation",
    "intitule",
    "nom du client",
    "client name",
    "company name",
    "customer name",
    "account name",
];
const GIVEN: &[&str] = &["prenom", "first name", "firstname", "given name"];
const CATEGORIES: &[&str] = &["categorie", "category", "type", "label", "etiquette"];
/// More values than this in a second column are not categories.
const MAX_CATEGORIES: usize = 12;

pub struct Row {
    /// Writings of the same name.
    pub names: Vec<String>,
    pub category: Option<String>,
}

#[derive(Default)]
pub struct Table {
    pub rows: Vec<Row>,
    pub ignored_columns: usize,
}

/// Where each thing is in a line.
struct Columns {
    name: usize,
    given: Option<usize>,
    category: Option<usize>,
}

pub fn read(text: &str) -> Table {
    let text = text.trim_start_matches('\u{feff}');
    for separator in [';', '\t', ','] {
        let lines = split(text, separator);
        let Some(first) = lines.first() else {
            return Table::default();
        };
        let width = first.len();
        if width < 2 {
            continue;
        }
        let columns = header(first).filter(|columns| {
            // "Novalys;client" is a line like the others, not the header.
            let cells = lines.iter().filter_map(|line| line.get(columns.name));
            let same = |cell: &&String| folded(cell.trim()) == folded(first[columns.name].trim());
            cells.filter(same).count() == 1
        });
        if let Some(columns) = columns {
            return table(&lines[1..], &columns, width);
        }
        if lines.len() > 1 && lines.iter().all(|line| line.len() == width) {
            let columns = Columns {
                name: 0,
                given: None,
                category: is_category(&lines).then_some(1),
            };
            return table(&lines, &columns, width);
        }
    }
    let lines = text.lines().enumerate().filter(|(index, line)| {
        // A header alone on its line is not a name.
        let is_header = *index == 0 && header(&[(*line).to_owned()]).is_some();
        !is_header && !line.trim().is_empty()
    });
    Table {
        rows: lines
            .map(|(_, line)| Row {
                names: vec![line.to_owned()],
                category: None,
            })
            .collect(),
        ignored_columns: 0,
    }
}

fn header(cells: &[String]) -> Option<Columns> {
    let cells: Vec<String> = cells.iter().map(|cell| folded(cell.trim())).collect();
    let position = |known: &[&str]| {
        let mut cells = cells.iter();
        cells.position(|cell| known.contains(&cell.as_str()))
    };
    Some(Columns {
        name: position(NAMES)?,
        given: position(GIVEN),
        category: position(CATEGORIES),
    })
}

/// Whether the second column of a file without a header says what each line
/// is: the same few words come again and again.
fn is_category(lines: &[Vec<String>]) -> bool {
    let cells = lines.iter().filter_map(|line| line.get(1));
    let mut values: Vec<&str> = cells.map(|cell| cell.trim()).collect();
    values.sort_unstable();
    values.dedup();
    let short = values.iter().all(|value| value.chars().count() <= 40);
    short && values.len() <= MAX_CATEGORIES && values.len() * 2 <= lines.len()
}

fn table(lines: &[Vec<String>], columns: &Columns, width: usize) -> Table {
    let rows = lines.iter().filter_map(|line| {
        let cell = |index: usize| {
            let cell = line.get(index)?.trim();
            (!cell.is_empty()).then_some(cell)
        };
        let name = cell(columns.name)?;
        Some(Row {
            names: match columns.given.and_then(cell) {
                Some(given) => both_orders(given, name),
                None => vec![name.to_owned()],
            },
            category: columns.category.and_then(cell).map(str::to_owned),
        })
    });
    let used = 1 + usize::from(columns.given.is_some()) + usize::from(columns.category.is_some());
    Table {
        rows: rows.collect(),
        ignored_columns: width.saturating_sub(used),
    }
}

/// Lines of cells. A quoted cell may hold separators and line ends.
fn split(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    let mut line = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    // Whether the cell holds only spaces so far: reading it again at every
    // quote would take the square of its length.
    let mut blank = true;
    let mut characters = text.chars().peekable();
    while let Some(c) = characters.next() {
        match c {
            '"' if quoted && characters.peek() == Some(&'"') => {
                characters.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if blank => {
                cell.clear();
                quoted = true;
                blank = false;
            }
            c if c == separator && !quoted => {
                line.push(std::mem::take(&mut cell));
                blank = true;
            }
            '\n' if !quoted => {
                line.push(std::mem::take(&mut cell));
                push_line(&mut lines, std::mem::take(&mut line));
                blank = true;
            }
            '\r' if !quoted => {}
            c => {
                blank &= c.is_whitespace();
                cell.push(c);
            }
        }
    }
    line.push(cell);
    push_line(&mut lines, line);
    lines
}

fn push_line(lines: &mut Vec<Vec<String>>, line: Vec<String>) {
    if line.iter().any(|cell| !cell.trim().is_empty()) {
        lines.push(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twelve megabytes of this kept a thread busy for hours.
    #[test]
    fn quotes_after_spaces_are_read_in_one_pass() {
        let text = " ".repeat(60_000) + "x" + &"\"".repeat(60_000);
        let started = std::time::Instant::now();
        let table = read(&text);
        assert_eq!(table.rows.len(), 1);
        let taken = started.elapsed();
        assert!(taken.as_secs() < 2, "{taken:?}");
    }
}
