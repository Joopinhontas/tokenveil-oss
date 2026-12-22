//! Exports for spreadsheets.

/// One line of a CSV file. A spreadsheet must never run a cell as a formula:
/// names come from users and from a directory.
pub fn line(cells: &[&str]) -> String {
    let cells: Vec<String> = cells.iter().map(|cell| self::cell(cell)).collect();
    cells.join(",") + "\r\n"
}

fn cell(text: &str) -> String {
    let formula = text.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']);
    let text = if formula {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([',', ';', '"', '\r', '\n', '\'']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_and_separators_are_neutralised() {
        assert_eq!(line(&["alice", "12"]), "alice,12\r\n");
        assert_eq!(
            line(&["=HYPERLINK(\"http://x.example\")", "@a", "a,b"]),
            "\"'=HYPERLINK(\"\"http://x.example\"\")\",\"'@a\",\"a,b\"\r\n"
        );
    }
}
