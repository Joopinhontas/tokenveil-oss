//! API keys. The key itself is shown once, only its digest is stored.

use rusqlite::{Connection, OptionalExtension, Row};
use serde::Serialize;

use super::accounts::find_user;
use super::{now, Result, Store};
use crate::crypto::{random_token, token_digest};

/// Calls a key may make per day on the HTTP API.
pub const DAILY_QUOTA: i64 = 500;
const SHOWN_PREFIX: usize = 12;

#[derive(Debug, Clone, Serialize)]
pub struct ApiKey {
    pub id: i64,
    pub label: String,
    /// First characters, to recognise the key.
    pub prefix: String,
    pub created_at: f64,
    pub last_used_at: Option<f64>,
    pub expires_at: Option<f64>,
    #[serde(serialize_with = "super::terms::zero_or_one")]
    pub revoked: bool,
    pub calls_today: i64,
    pub calls_day: Option<String>,
    pub kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRefusal {
    Unknown,
    Revoked,
    Expired,
    Quota,
    /// Nobody vouches for the owner any more.
    Closed,
}

struct KeyState {
    id: i64,
    username: String,
    revoked: bool,
    expires_at: Option<f64>,
    calls_today: i64,
}

impl KeyState {
    fn refusal(&self) -> Option<KeyRefusal> {
        if self.revoked {
            Some(KeyRefusal::Revoked)
        } else if self.expires_at.is_some_and(|at| at < now()) {
            Some(KeyRefusal::Expired)
        } else {
            None
        }
    }
}

const FIND_KEY: &str = "SELECT id, username, revoked, expires_at,
        iif(calls_day = date('now'), calls_today, 0)
     FROM api_keys WHERE key_hash = ?1";

fn read_state(row: &Row<'_>) -> rusqlite::Result<KeyState> {
    Ok(KeyState {
        id: row.get(0)?,
        username: row.get(1)?,
        revoked: row.get(2)?,
        expires_at: row.get(3)?,
        calls_today: row.get(4)?,
    })
}

impl Store {
    /// Returns the identifier and the key, which cannot be read again.
    pub fn create_api_key(
        &self,
        username: &str,
        label: &str,
        kind: &str,
        expires_at: Option<f64>,
    ) -> Result<(i64, String)> {
        let key = format!("tkv_{}", random_token()?);
        let id = self.write(|db| {
            db.execute(
                "INSERT INTO api_keys (username, label, key_hash, prefix, kind, created_at,
                     expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                (
                    username,
                    label,
                    token_digest(&key),
                    &key[..SHOWN_PREFIX],
                    kind,
                    now(),
                    expires_at,
                ),
            )?;
            Ok(db.last_insert_rowid())
        })?;
        Ok((id, key))
    }

    pub fn api_keys(&self, username: &str) -> Result<Vec<ApiKey>> {
        self.read(|db| {
            let mut query = db.prepare(
                "SELECT id, label, prefix, created_at, last_used_at, expires_at, revoked,
                     iif(calls_day = date('now'), calls_today, 0), calls_day, kind
                 FROM api_keys WHERE username = ?1 ORDER BY created_at DESC, id DESC",
            )?;
            let keys = query.query_map([username], |r| {
                Ok(ApiKey {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    prefix: r.get(2)?,
                    created_at: r.get(3)?,
                    last_used_at: r.get(4)?,
                    expires_at: r.get(5)?,
                    revoked: r.get(6)?,
                    calls_today: r.get(7)?,
                    calls_day: r.get(8)?,
                    kind: r.get(9)?,
                })
            })?;
            Ok(keys.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Returns false when the user has no such key.
    pub fn delete_api_key(&self, username: &str, id: i64) -> Result<bool> {
        self.write(|db| {
            let deleted = db.execute(
                "DELETE FROM api_keys WHERE id = ?2 AND username = ?1",
                (username, id),
            )?;
            Ok(deleted == 1)
        })
    }

    /// Owner of a key, counting one call against its daily quota.
    pub fn use_api_key(&self, key: &str) -> Result<std::result::Result<String, KeyRefusal>> {
        self.write(|db| {
            let state = db
                .query_row(FIND_KEY, [token_digest(key)], read_state)
                .optional()?;
            let Some(state) = state else {
                return Ok(Err(KeyRefusal::Unknown));
            };
            if let Some(refusal) = state.refusal() {
                return Ok(Err(refusal));
            }
            if !self.vouched(db, &state.username)? {
                return Ok(Err(KeyRefusal::Closed));
            }
            if state.calls_today >= DAILY_QUOTA {
                return Ok(Err(KeyRefusal::Quota));
            }
            db.execute(
                "UPDATE api_keys SET last_used_at = ?2, calls_today = ?3, calls_day = date('now')
                 WHERE id = ?1",
                (state.id, now(), state.calls_today + 1),
            )?;
            Ok(Ok(state.username))
        })
    }

    fn vouched(&self, db: &Connection, username: &str) -> Result<bool> {
        let trust = self.trust();
        Ok(find_user(db, username)?.is_some_and(|user| trust.holds(&user)))
    }

    /// Owner of a key used by the gateway. No quota: one action of a coding
    /// agent makes many requests.
    pub fn api_key_owner(&self, key: &str) -> Result<Option<String>> {
        let state = self.read(|db| {
            let state = db
                .query_row(FIND_KEY, [token_digest(key)], read_state)
                .optional()?
                .filter(|state| state.refusal().is_none());
            Ok(match state {
                Some(state) if self.vouched(db, &state.username)? => Some(state),
                _ => None,
            })
        })?;
        let Some(state) = state else {
            return Ok(None);
        };
        self.write(|db| {
            db.execute(
                "UPDATE api_keys SET last_used_at = ?2
                 WHERE id = ?1 AND (last_used_at IS NULL OR last_used_at < ?2 - 60)",
                (state.id, now()),
            )?;
            Ok(())
        })?;
        Ok(Some(state.username))
    }
}
