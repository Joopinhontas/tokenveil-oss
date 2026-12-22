//! Mappings addressed by an unguessable code: shares between colleagues and
//! sessions of the public API.

use std::collections::BTreeSet;

use rusqlite::{OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use tv_core::Session;

use super::{now, place, Result, Store};
use crate::crypto::random_token;

const TITLE: &str = "mapping_shares.title_sealed";
const MAPPING: &str = "mapping_shares.mapping_sealed";
const PREVIEW: &str = "mapping_shares.preview_sealed";

const FILES: &str = "mapping_shares.files_sealed";
/// Files remembered for one mapping, the latest ones.
const MAX_FILES: usize = 20;

/// A file that was masked with a mapping. Its name may hold real values.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopiedFile {
    pub name: String,
    /// The tokens that its copy held when it left.
    pub tokens: BTreeSet<String>,
}

pub struct NewShare<'a> {
    pub title: Option<&'a str>,
    pub session: &'a Session,
    /// The masked text.
    pub preview: &'a str,
    pub expires_at: Option<f64>,
    pub export_allowed: bool,
    pub files: &'a [CopiedFile],
    /// A session of the public API: only its owner restores with it, while a
    /// share answers to whoever holds its code.
    pub owner_only: bool,
}

/// A share without its real values.
#[derive(Debug, Clone, Serialize)]
pub struct Share {
    pub share_code: String,
    pub title: Option<String>,
    pub anonymized_preview: String,
    /// Names of the files that were masked with it, for its owner only.
    pub files: Vec<String>,
    pub created_at: f64,
    pub expires_at: Option<f64>,
    #[serde(serialize_with = "super::terms::zero_or_one")]
    pub revoked: bool,
    pub uses: i64,
    pub last_used_at: Option<f64>,
    pub export_allowed: bool,
    pub status: &'static str,
}

const COLUMNS: &str = "share_code, title_sealed, preview_sealed, created_at, expires_at, revoked,
    uses, last_used_at, export_allowed, files_sealed";

/// A share of the user ?1 with the code ?2, still valid at ?3.
const USABLE: &str = "share_code = ?2 AND username = ?1 AND NOT revoked
    AND mapping_sealed IS NOT NULL AND (expires_at IS NULL OR expires_at >= ?3)";

struct SealedShare {
    title: Option<Vec<u8>>,
    preview: Vec<u8>,
    files: Option<Vec<u8>>,
    share: Share,
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<SealedShare> {
    let (expires_at, revoked): (Option<f64>, bool) = (row.get(4)?, row.get(5)?);
    let status = if revoked {
        "revoked"
    } else if expires_at.is_some_and(|at| at < now()) {
        "expired"
    } else {
        "active"
    };
    let share = Share {
        share_code: row.get(0)?,
        title: None,
        anonymized_preview: String::new(),
        files: Vec::new(),
        created_at: row.get(3)?,
        expires_at,
        revoked,
        uses: row.get(6)?,
        last_used_at: row.get(7)?,
        export_allowed: row.get(8)?,
        status,
    };
    Ok(SealedShare {
        title: row.get(1)?,
        preview: row.get(2)?,
        files: row.get(9)?,
        share,
    })
}

impl Store {
    /// Returns the code of the share.
    pub fn create_share(&self, username: &str, share: &NewShare<'_>) -> Result<String> {
        let code = format!("TV-{}", random_token()?);
        let seal = |column, text: &str| self.keys.seal(&place(column, &code), text.as_bytes());
        let title = share.title.map(|title| seal(TITLE, title)).transpose()?;
        let preview = seal(PREVIEW, share.preview)?;
        let mapping = self.seal_session(&place(MAPPING, &code), share.session)?;
        let files = self.seal_files(&code, share.files)?;
        self.write(|db| {
            db.execute(
                "INSERT INTO mapping_shares (share_code, username, title_sealed, mapping_sealed,
                     preview_sealed, created_at, expires_at, export_allowed, files_sealed,
                     owner_only)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                (
                    &code,
                    username,
                    title,
                    mapping,
                    preview,
                    now(),
                    share.expires_at,
                    share.export_allowed,
                    files,
                    share.owner_only,
                ),
            )?;
            Ok(())
        })?;
        Ok(code)
    }

    pub fn shares(&self, username: &str) -> Result<Vec<Share>> {
        let rows = self.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS} FROM mapping_shares WHERE username = ?1
                 ORDER BY created_at DESC"
            ))?;
            let rows = query.query_map([username], read_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        rows.into_iter().map(|row| self.open_share(row)).collect()
    }

    /// A share that belongs to `username`.
    pub fn share(&self, username: &str, code: &str) -> Result<Option<Share>> {
        let row = self.read(|db| {
            Ok(db
                .query_row(
                    &format!(
                        "SELECT {COLUMNS} FROM mapping_shares
                         WHERE share_code = ?2 AND username = ?1"
                    ),
                    (username, code),
                    read_row,
                )
                .optional()?)
        })?;
        row.map(|row| self.open_share(row)).transpose()
    }

    fn seal_files(&self, code: &str, files: &[CopiedFile]) -> Result<Option<Vec<u8>>> {
        if files.is_empty() {
            return Ok(None);
        }
        let files = serde_json::to_vec(files)?;
        Ok(Some(self.keys.seal(&place(FILES, code), &files)?))
    }

    fn open_files(&self, code: &str, sealed: Option<Vec<u8>>) -> Result<Vec<CopiedFile>> {
        let Some(sealed) = sealed else {
            return Ok(Vec::new());
        };
        let files = self.keys.open(&place(FILES, code), &sealed)?;
        Ok(serde_json::from_slice(&files)?)
    }

    fn open_share(&self, sealed: SealedShare) -> Result<Share> {
        let SealedShare {
            title,
            preview,
            files,
            share,
        } = sealed;
        let code = &share.share_code;
        let files = self.open_files(code, files)?.into_iter();
        let files = files.map(|file| file.name).collect();
        let title = title
            .map(|sealed| self.keys.open_text(&place(TITLE, code), &sealed))
            .transpose()?;
        let anonymized_preview = self.keys.open_text(&place(PREVIEW, code), &preview)?;
        Ok(Share {
            title,
            anonymized_preview,
            files,
            ..share
        })
    }

    /// Changes the mapping of a share that belongs to `username` and is still
    /// valid. `None` when there is none.
    pub fn extend_share<T>(
        &self,
        username: &str,
        code: &str,
        change: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<Option<T>> {
        let place = place(MAPPING, code);
        self.write(|db| {
            let sealed: Option<Vec<u8>> = db
                .query_row(
                    &format!("SELECT mapping_sealed FROM mapping_shares WHERE {USABLE}"),
                    (username, code, now()),
                    |r| r.get(0),
                )
                .optional()?;
            let Some(sealed) = sealed else {
                return Ok(None);
            };
            let mut session = self.open_session(&place, &sealed)?;
            let result = change(&mut session)?;
            db.execute(
                "UPDATE mapping_shares SET mapping_sealed = ?2 WHERE share_code = ?1",
                (code, self.seal_session(&place, &session)?),
            )?;
            Ok(Some(result))
        })
    }

    /// Remembers a file that was masked with a share. Nothing happens when the
    /// share ended in between.
    pub fn add_copied_file(&self, username: &str, code: &str, file: CopiedFile) -> Result<()> {
        self.write(|db| {
            let sealed: Option<Option<Vec<u8>>> = db
                .query_row(
                    &format!("SELECT files_sealed FROM mapping_shares WHERE {USABLE}"),
                    (username, code, now()),
                    |r| r.get(0),
                )
                .optional()?;
            let Some(sealed) = sealed else {
                return Ok(());
            };
            let mut files = self.open_files(code, sealed)?;
            files.push(file);
            let extra = files.len().saturating_sub(MAX_FILES);
            db.execute(
                "UPDATE mapping_shares SET files_sealed = ?2 WHERE share_code = ?1",
                (code, self.seal_files(code, &files[extra..])?),
            )?;
            Ok(())
        })
    }

    /// The files masked with a code that is still valid. Whoever holds the
    /// code reads the values anyway.
    pub fn copied_files(&self, code: &str) -> Result<Vec<CopiedFile>> {
        let sealed: Option<Option<Vec<u8>>> = self.read(|db| {
            Ok(db
                .query_row(
                    "SELECT files_sealed FROM mapping_shares
                     WHERE share_code = ?1 AND NOT revoked
                         AND (expires_at IS NULL OR expires_at >= ?2)",
                    (code, now()),
                    |r| r.get(0),
                )
                .optional()?)
        })?;
        self.open_files(code, sealed.flatten())
    }

    /// Real values behind a code that is still valid, for `reader`, counting
    /// one use. Whoever holds the code of a share may use it: callers must
    /// audit the use. A session of the public API has no other reader than
    /// its owner: for anybody else it does not exist.
    pub fn use_share(&self, code: &str, reader: &str) -> Result<Option<Session>> {
        let sealed = self.write(|db| {
            let sealed: Option<Vec<u8>> = db
                .query_row(
                    "UPDATE mapping_shares SET uses = uses + 1, last_used_at = ?2
                     WHERE share_code = ?1 AND NOT revoked AND mapping_sealed IS NOT NULL
                         AND (expires_at IS NULL OR expires_at >= ?2)
                         AND (NOT owner_only OR username = ?3)
                     RETURNING mapping_sealed",
                    (code, now(), reader),
                    |r| r.get(0),
                )
                .optional()?;
            Ok(sealed)
        })?;
        sealed
            .map(|sealed| self.open_session(&place(MAPPING, code), &sealed))
            .transpose()
    }

    /// Erases the real values at once and for good. Returns false when the
    /// user has no such share.
    pub fn revoke_share(&self, username: &str, code: &str) -> Result<bool> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE mapping_shares SET revoked = 1, mapping_sealed = NULL,
                     files_sealed = NULL
                 WHERE share_code = ?2 AND username = ?1",
                (username, code),
            )?;
            Ok(changed == 1)
        })
    }

    /// Returns false when the user has no such share.
    pub fn delete_share(&self, username: &str, code: &str) -> Result<bool> {
        self.write(|db| {
            let deleted = db.execute(
                "DELETE FROM mapping_shares WHERE share_code = ?2 AND username = ?1",
                (username, code),
            )?;
            Ok(deleted == 1)
        })
    }
}
