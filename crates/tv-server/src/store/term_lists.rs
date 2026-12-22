//! Lists of protected terms that are replaced as a whole: one sealed document
//! each. Nothing here is ever logged, and only an administrator reads it.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, Transaction};
use serde::Serialize;
use zeroize::Zeroizing;

use super::{now, place, Result, Store};

/// A list given by an administrator.
const IMPORT: &str = "import";
/// The only list that the directory fills.
const DIRECTORY: &str = "directory";

const NAME: &str = "term_lists.name_sealed";
const TERMS: &str = "term_lists.terms_sealed";

/// Terms of a list, by category.
pub type ListTerms = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, Serialize)]
pub struct TermList {
    pub id: i64,
    pub name: String,
    pub kind: String,
    /// How many terms it holds.
    pub terms: i64,
    pub updated_by: String,
    pub updated_at: f64,
}

impl Store {
    /// The lists, without their terms.
    pub fn term_lists(&self) -> Result<Vec<TermList>> {
        let rows = self.read(|db| {
            let mut query = db.prepare(
                "SELECT id, name_sealed, kind, terms, updated_by, updated_at FROM term_lists
                 ORDER BY kind, id",
            )?;
            let rows = query.query_map([], |r| {
                let sealed: Vec<u8> = r.get(1)?;
                let list = TermList {
                    id: r.get(0)?,
                    name: String::new(),
                    kind: r.get(2)?,
                    terms: r.get(3)?,
                    updated_by: r.get(4)?,
                    updated_at: r.get(5)?,
                };
                Ok((sealed, list))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        rows.into_iter()
            .map(|(sealed, list)| {
                let name = self.keys.open_text(&place(NAME, list.id), &sealed)?;
                Ok(TermList { name, ..list })
            })
            .collect()
    }

    /// The terms of every list.
    pub fn listed_terms(&self) -> Result<Vec<ListTerms>> {
        let rows: Vec<(i64, Vec<u8>)> = self.read(|db| {
            let mut query = db.prepare("SELECT id, terms_sealed FROM term_lists ORDER BY id")?;
            let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        rows.into_iter()
            .map(|(id, sealed)| self.opened(id, &sealed))
            .collect()
    }

    fn opened(&self, id: i64, sealed: &[u8]) -> Result<ListTerms> {
        let clear = Zeroizing::new(self.keys.open(&place(TERMS, id), sealed)?);
        Ok(serde_json::from_slice(&clear)?)
    }

    /// Adds a list given by an administrator.
    pub fn add_term_list(&self, by: &str, name: &str, terms: &ListTerms) -> Result<i64> {
        self.write(|db| {
            let id = new_list(db, IMPORT)?;
            self.fill_list(db, id, by, name, terms)?;
            Ok(id)
        })
    }

    /// Replaces a whole list given by an administrator, and no other one.
    /// Returns false when there is no such list.
    pub fn replace_term_list(
        &self,
        by: &str,
        id: i64,
        name: &str,
        terms: &ListTerms,
    ) -> Result<bool> {
        self.write(|db| {
            let sql = "SELECT 1 FROM term_lists WHERE id = ?1 AND kind = ?2";
            let known = db.query_row(sql, (id, IMPORT), |_| Ok(())).optional()?;
            if known.is_some() {
                self.fill_list(db, id, by, name, terms)?;
            }
            Ok(known.is_some())
        })
    }

    /// Replaces what the directory gave.
    pub fn save_directory_terms(&self, terms: &ListTerms) -> Result<()> {
        if self.directory_terms()?.as_ref() == Some(terms) {
            return Ok(());
        }
        self.write(|db| {
            let sql = "SELECT id FROM term_lists WHERE kind = ?1";
            let known = db.query_row(sql, [DIRECTORY], |r| r.get(0)).optional()?;
            let id = match known {
                Some(id) => id,
                None => new_list(db, DIRECTORY)?,
            };
            self.fill_list(db, id, "", "", terms)
        })
    }

    fn directory_terms(&self) -> Result<Option<ListTerms>> {
        let row: Option<(i64, Vec<u8>)> = self.read(|db| {
            let sql = "SELECT id, terms_sealed FROM term_lists WHERE kind = ?1";
            let row = db.query_row(sql, [DIRECTORY], |r| Ok((r.get(0)?, r.get(1)?)));
            Ok(row.optional()?)
        })?;
        row.map(|(id, sealed)| self.opened(id, &sealed)).transpose()
    }

    /// Returns false when there is no such list.
    pub fn delete_term_list(&self, id: i64) -> Result<bool> {
        self.write(|db| {
            self.terms_changed(db);
            let sql = "DELETE FROM term_lists WHERE id = ?1 AND kind = ?2";
            Ok(db.execute(sql, (id, IMPORT))? == 1)
        })
    }

    pub fn delete_directory_terms(&self) -> Result<()> {
        self.write(|db| {
            self.terms_changed(db);
            db.execute("DELETE FROM term_lists WHERE kind = ?1", [DIRECTORY])?;
            Ok(())
        })
    }

    fn fill_list(
        &self,
        db: &Transaction<'_>,
        id: i64,
        by: &str,
        name: &str,
        terms: &ListTerms,
    ) -> Result<()> {
        self.terms_changed(db);
        let clear = Zeroizing::new(serde_json::to_vec(terms)?);
        db.execute(
            "UPDATE term_lists SET name_sealed = ?2, terms_sealed = ?3, terms = ?4,
                 updated_by = ?5, updated_at = ?6 WHERE id = ?1",
            (
                id,
                self.keys.seal(&place(NAME, id), name.as_bytes())?,
                self.keys.seal(&place(TERMS, id), &clear)?,
                terms.values().map(Vec::len).sum::<usize>() as i64,
                by,
                now(),
            ),
        )?;
        Ok(())
    }
}

/// The identifier is part of what is sealed: the row comes first.
fn new_list(db: &Transaction<'_>, kind: &str) -> Result<i64> {
    db.execute(
        "INSERT INTO term_lists (kind, name_sealed, terms_sealed, terms, updated_by, updated_at)
         VALUES (?1, x'', x'', 0, '', 0)",
        [kind],
    )?;
    Ok(db.last_insert_rowid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(list: &[(&str, &[&str])]) -> ListTerms {
        let owned = |terms: &[&str]| terms.iter().map(|term| (*term).to_owned()).collect();
        list.iter()
            .map(|(label, terms)| ((*label).to_owned(), owned(terms)))
            .collect()
    }

    #[test]
    fn a_list_is_replaced_alone_and_never_stored_in_clear() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        let clients = terms(&[("CLIENT", &["Novalys", "Batirec"])]);
        let id = store
            .add_term_list("admin", "Clients 2026", &clients)
            .unwrap();
        let sites = terms(&[("SITE", &["Kervoal"])]);
        store.add_term_list("admin", "Sites", &sites).unwrap();
        let people = terms(&[("PERSON", &["Carla Dumont"])]);
        store.save_directory_terms(&people).unwrap();

        let newer = terms(&[("CLIENT", &["Novalys"])]);
        assert!(store
            .replace_term_list("other", id, "Clients", &newer)
            .unwrap());
        assert_eq!(
            store.listed_terms().unwrap(),
            [newer.clone(), sites, people]
        );
        let lists = store.term_lists().unwrap();
        assert_eq!(lists.len(), 3);
        let clients = lists.iter().find(|list| list.id == id).unwrap();
        assert_eq!((clients.name.as_str(), clients.terms), ("Clients", 1));
        assert_eq!(clients.updated_by, "other");

        // The list of the directory is not one that an administrator changes.
        let directory = lists.iter().find(|list| list.kind == DIRECTORY).unwrap();
        assert!(!store
            .replace_term_list("admin", directory.id, "x", &newer)
            .unwrap());
        assert!(!store.delete_term_list(directory.id).unwrap());
        assert!(store.delete_term_list(id).unwrap());
        assert!(!store.delete_term_list(id).unwrap());
        store.delete_directory_terms().unwrap();
        assert_eq!(store.term_lists().unwrap().len(), 1);

        drop(store);
        for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
            let bytes = std::fs::read(file.path()).unwrap_or_default();
            for secret in ["Novalys", "Kervoal", "Clients 2026", "Dumont"] {
                let found = bytes.windows(secret.len()).any(|w| w == secret.as_bytes());
                assert!(!found, "{secret} in {:?}", file.path());
            }
        }
    }
}
