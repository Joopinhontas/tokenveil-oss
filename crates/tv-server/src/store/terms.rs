//! Words and patterns that the organisation always masks.

use rusqlite::Row;
use serde::{Serialize, Serializer};

use super::{now, place, Result, Store};

const TERM: &str = "custom_terms.term_sealed";
const COLUMNS: &str =
    "id, term_sealed, is_regex, label, created_by, created_at, locked, scope_username";

#[derive(Debug, Clone, Serialize)]
pub struct CustomTerm {
    pub id: i64,
    pub term: String,
    #[serde(serialize_with = "zero_or_one")]
    pub is_regex: bool,
    pub label: String,
    pub created_by: Option<String>,
    pub created_at: f64,
    /// Only an administrator may delete it.
    #[serde(serialize_with = "zero_or_one")]
    pub locked: bool,
    /// `None` applies to everyone.
    pub scope_username: Option<String>,
}

/// Lists of the API write flags as numbers, like the first version did.
pub fn zero_or_one<S: Serializer>(
    flag: &bool,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_u8(u8::from(*flag))
}

pub struct NewTerm {
    pub term: String,
    pub is_regex: bool,
    pub label: String,
    pub locked: bool,
    pub scope_username: Option<String>,
}

impl Store {
    pub fn all_terms(&self) -> Result<Vec<CustomTerm>> {
        self.read_terms("1", "")
    }

    /// Terms that apply to everyone.
    pub fn common_terms(&self) -> Result<Vec<CustomTerm>> {
        self.read_terms("scope_username IS NULL", "")
    }

    /// Terms that apply to `username` alone.
    pub fn own_terms(&self, username: &str) -> Result<Vec<CustomTerm>> {
        self.read_terms("scope_username = ?1", username)
    }

    fn read_terms(&self, filter: &str, username: &str) -> Result<Vec<CustomTerm>> {
        let rows = self.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS} FROM custom_terms
                 WHERE ({filter}) AND ?1 IS NOT NULL ORDER BY created_at, id"
            ))?;
            let rows = query.query_map([username], read_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        rows.into_iter()
            .map(|(sealed, term)| {
                let text = self.keys.open_text(&place(TERM, &term.label), &sealed)?;
                Ok(CustomTerm { term: text, ..term })
            })
            .collect()
    }

    pub fn add_terms(&self, created_by: &str, terms: &[NewTerm]) -> Result<Vec<i64>> {
        self.write(|db| {
            self.terms_changed(db);
            terms
                .iter()
                .map(|term| {
                    let place = place(TERM, &term.label);
                    db.execute(
                        "INSERT INTO custom_terms (term_sealed, is_regex, label, created_by,
                             created_at, locked, scope_username)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        (
                            self.keys.seal(&place, term.term.as_bytes())?,
                            term.is_regex,
                            &term.label,
                            created_by,
                            now(),
                            term.locked,
                            &term.scope_username,
                        ),
                    )?;
                    Ok(db.last_insert_rowid())
                })
                .collect()
        })
    }

    /// Returns how many of the terms exist.
    pub fn lock_terms(&self, ids: &[i64], locked: bool) -> Result<usize> {
        self.write(|db| {
            self.terms_changed(db);
            let mut changed = 0;
            for id in ids {
                changed += db.execute(
                    "UPDATE custom_terms SET locked = ?2 WHERE id = ?1",
                    (id, locked),
                )?;
            }
            Ok(changed)
        })
    }

    /// Returns false when there is no such term.
    pub fn scope_term(&self, id: i64, username: Option<&str>) -> Result<bool> {
        self.write(|db| {
            self.terms_changed(db);
            let changed = db.execute(
                "UPDATE custom_terms SET scope_username = ?2 WHERE id = ?1",
                (id, username),
            )?;
            Ok(changed == 1)
        })
    }

    pub fn delete_term(&self, id: i64) -> Result<()> {
        self.write(|db| {
            self.terms_changed(db);
            db.execute("DELETE FROM custom_terms WHERE id = ?1", [id])?;
            Ok(())
        })
    }
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<(Vec<u8>, CustomTerm)> {
    Ok((
        row.get(1)?,
        CustomTerm {
            id: row.get(0)?,
            term: String::new(),
            is_regex: row.get(2)?,
            label: row.get(3)?,
            created_by: row.get(4)?,
            created_at: row.get(5)?,
            locked: row.get(6)?,
            scope_username: row.get(7)?,
        },
    ))
}
