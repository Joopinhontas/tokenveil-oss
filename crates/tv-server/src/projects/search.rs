//! Full-text search in the knowledge of one project, for one question.
//!
//! The index holds real text. It lives in the memory of this call only: no
//! file, no temporary file, nothing kept for the next user.

use std::collections::BTreeSet;

use rusqlite::{Connection, OpenFlags};

use crate::store::estimate_tokens;

/// Extracts beyond this number say little about the question.
const MAX_EXTRACTS: usize = 24;
const MAX_WORDS: usize = 64;

/// Positions of the entries, given as name and text, that match the questions
/// best and fit in `room` tokens. A later question only gets the room that the
/// earlier ones leave.
pub fn best<'a>(
    entries: impl Iterator<Item = (&'a str, &'a str)>,
    questions: &[String],
    room: usize,
) -> rusqlite::Result<BTreeSet<usize>> {
    let db = index()?;
    let mut sizes = Vec::new();
    {
        let mut insert = db.prepare("INSERT INTO entry (rowid, name, body) VALUES (?1, ?2, ?3)")?;
        for (name, body) in entries {
            insert.execute((sizes.len() as i64, name, body))?;
            sizes.push(estimate_tokens(body));
        }
    }
    let mut select = db.prepare(
        "SELECT rowid FROM entry WHERE entry MATCH ?1 ORDER BY bm25(entry, 2.0, 1.0), rowid
         LIMIT ?2",
    )?;
    let mut kept = BTreeSet::new();
    let mut left = room;
    for query in questions.iter().map(|question| query_of(question)) {
        if query.is_empty() {
            continue;
        }
        let found = select.query_map((query, MAX_EXTRACTS as i64), |row| row.get::<_, i64>(0))?;
        for position in found {
            let position = usize::try_from(position?).unwrap_or(usize::MAX);
            let Some(size) = sizes.get(position).filter(|size| **size <= left) else {
                continue;
            };
            if kept.insert(position) {
                left -= size;
            }
        }
    }
    Ok(kept)
}

fn index() -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(
        ":memory:",
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // Sorting and large statements would otherwise use files.
    db.pragma_update(None, "temp_store", "memory")?;
    db.execute_batch(
        "CREATE VIRTUAL TABLE entry USING fts5(
             name, body, content = '', tokenize = 'unicode61 remove_diacritics 2'
         )",
    )?;
    Ok(db)
}

/// Any word of the question, alone or at the start of a longer one. Only
/// letters and digits get in: nothing typed is read as a search operator.
fn query_of(question: &str) -> String {
    let words: BTreeSet<String> = question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() > 1)
        .map(str::to_lowercase)
        .take(MAX_WORDS)
        .collect();
    let terms: Vec<String> = words
        .iter()
        .map(|word| {
            let prefix = if word.chars().count() > 3 { "*" } else { "" };
            format!("\"{word}\"{prefix}")
        })
        .collect();
    terms.join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(entries: &[(&str, &str)], question: &str, room: usize) -> Vec<usize> {
        let found = best(entries.iter().copied(), &[question.to_owned()], room).unwrap();
        found.into_iter().collect()
    }

    #[test]
    fn the_best_extracts_come_first_and_fit() {
        let entries = [
            ("notes", "Le service de nuit ferme à six heures."),
            ("contrat", "Le préavis de résiliation est de trois mois."),
            (
                "contrat",
                "La résiliation du contrat suit le préavis, préavis compris.",
            ),
        ];
        assert_eq!(find(&entries, "Quel preavis pour resilier ?", 1000), [1, 2]);
        assert_eq!(find(&entries, "PRÉAVIS", 16), [1], "only what fits");
        assert_eq!(find(&entries, "service", 1000), [0]);
        assert!(find(&entries, "zzz", 1000).is_empty());
        assert!(find(&entries, "? !", 1000).is_empty());
    }

    #[test]
    fn operators_typed_in_a_question_are_words() {
        let entries = [("a", "alpha"), ("b", "beta NOT gamma")];
        for question in [
            "alpha\" OR body:*",
            "NEAR(alpha, 2)",
            "name : alpha -beta\"\"*",
        ] {
            assert!(find(&entries, question, 1000).contains(&0), "{question}");
        }
    }

    #[test]
    fn the_index_never_touches_a_file() {
        let db = index().unwrap();
        assert_eq!(db.path(), Some(""));
        let store: i64 = db
            .pragma_query_value(None, "temp_store", |row| row.get(0))
            .unwrap();
        assert_eq!(store, 2);
    }
}
