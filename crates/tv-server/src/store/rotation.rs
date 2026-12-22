//! Replacement of the master key.

use std::path::Path;

use super::{place, DbError, DirectoryLock, Result, Store, MASTER_KEY};
use crate::crypto::{forget_older_keys, prepend_new_key};

/// Every encrypted column: table, column, and the SQL expression of the
/// identifier that completes its place.
pub(super) const SEALED: &[(&str, &str, &str)] = &[
    ("meta", "value", "key"),
    ("settings", "value_sealed", "key"),
    ("projects", "name_sealed", "id"),
    ("projects", "description_sealed", "id"),
    ("projects", "instructions_sealed", "id"),
    ("project_items", "name_sealed", "id"),
    ("project_items", "content_sealed", "id"),
    ("conversations", "title_sealed", "lower(username)"),
    ("conversations", "mapping_sealed", "id"),
    ("messages", "content_sealed", "conversation_id"),
    ("tool_steps", "step_sealed", "conversation_id"),
    ("memory_lines", "line_sealed", "lower(username)"),
    ("custom_terms", "term_sealed", "label"),
    ("term_lists", "name_sealed", "id"),
    ("term_lists", "terms_sealed", "id"),
    ("mapping_shares", "title_sealed", "share_code"),
    ("mapping_shares", "mapping_sealed", "share_code"),
    ("mapping_shares", "preview_sealed", "share_code"),
    ("mapping_shares", "files_sealed", "share_code"),
    ("file_jobs", "mapping_sealed", "job_id"),
    ("gateway_sessions", "mapping_sealed", "id"),
    (
        "personal_accounts",
        "credentials_sealed",
        "lower(username) || '/' || provider",
    ),
    ("connections", "credentials_sealed", "provider"),
    ("connectors", "key_sealed", "id"),
    ("connectors", "client_sealed", "id"),
    ("connector_tools", "definition_sealed", "connector_id"),
    (
        "connector_accounts",
        "tokens_sealed",
        "connector_id || '/' || lower(username)",
    ),
];

impl Store {
    /// Encrypts again, with the current key, whatever still uses an older one.
    pub(super) fn reencrypt(&self) -> Result<()> {
        let mut changed = 0;
        self.write(|db| {
            for (table, column, id) in SEALED {
                let mut query = db.prepare(&format!(
                    "SELECT rowid, CAST({id} AS TEXT), {column} FROM {table} \
                     WHERE {column} IS NOT NULL"
                ))?;
                let mut update = db.prepare(&format!(
                    "UPDATE {table} SET {column} = ?1 WHERE rowid = ?2"
                ))?;
                let mut rows = query.query([])?;
                while let Some(row) = rows.next()? {
                    let sealed: Vec<u8> = row.get(2)?;
                    if self.keys.is_current(&sealed) {
                        continue;
                    }
                    let place = place(&format!("{table}.{column}"), row.get::<_, String>(1)?);
                    let clear = self.keys.open(&place, &sealed)?;
                    update.execute((self.keys.seal(&place, &clear)?, row.get::<_, i64>(0)?))?;
                    changed += 1;
                }
            }
            Ok(())
        })?;
        tracing::info!(changed, "stored values now use the current master key");
        Ok(())
    }

    /// The key file still lists keys that nothing uses any more.
    pub fn old_keys_can_be_removed(&self) -> bool {
        self.keys.has_older_keys()
    }
}

/// Replaces the generated master key. The server must be stopped.
///
/// Interrupted at any point, it leaves a key file that opens the database:
/// the old key is only forgotten once every value is encrypted again.
pub fn rotate_master_key(data_dir: &Path) -> std::result::Result<(), DbError> {
    let key_file = data_dir.join(MASTER_KEY);
    // A running server would keep writing with the old key.
    drop(DirectoryLock::acquire(data_dir)?);
    prepend_new_key(&key_file)?;
    drop(Store::open(data_dir, None)?);
    forget_older_keys(&key_file)?;
    Ok(())
}
