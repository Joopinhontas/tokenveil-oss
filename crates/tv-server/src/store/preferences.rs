//! Personal preferences. They change how things look, never what is masked.

use std::collections::BTreeMap;

use super::{Result, Store};

impl Store {
    pub fn preferences(&self, username: &str) -> Result<BTreeMap<String, String>> {
        self.read(|db| {
            let mut query =
                db.prepare_cached("SELECT key, value FROM preferences WHERE username = ?1")?;
            let rows = query.query_map([username], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn save_preferences(
        &self,
        username: &str,
        values: &BTreeMap<String, String>,
    ) -> Result<()> {
        self.write(|db| {
            for (key, value) in values {
                db.execute(
                    "INSERT OR REPLACE INTO preferences VALUES (?1, ?2, ?3)",
                    (username, key, value),
                )?;
            }
            Ok(())
        })
    }
}
