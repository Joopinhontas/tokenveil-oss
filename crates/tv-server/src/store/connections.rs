//! AI accounts: company connections and personal accounts. The credentials are
//! the JSON document that the provider layer understands.

use std::collections::BTreeMap;

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{OptionalExtension, Row, ToSql};
use serde::Serialize;

use super::accounts::text_column;
use super::{now, place, Result, Store};
use crate::settings::Secret;

const COMPANY: &str = "connections.credentials_sealed";
const PERSONAL: &str = "personal_accounts.credentials_sealed";

/// A company connection, without its credentials.
#[derive(Debug, Clone)]
pub struct CompanyConnection {
    pub id: i64,
    pub provider: String,
    pub name: String,
    /// Masked reminder of the credentials.
    pub hint: String,
    /// Empty: every model.
    pub allowed_models: Vec<String>,
    /// Empty: every user.
    pub groups: Vec<String>,
    pub is_default: bool,
    pub created_at: f64,
    pub updated_at: f64,
    /// Set by the configuration of the server, so not editable.
    pub managed: bool,
    pub state: ContractState,
    pub detail: String,
    pub checked_at: Option<f64>,
}

/// State of a contract, as last seen in an answer of the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContractState {
    Ok,
    /// No credit left.
    Exhausted,
    /// The credentials are refused.
    Revoked,
    Unreachable,
}
text_column!(ContractState {
    Ok = "ok",
    Exhausted = "exhausted",
    Revoked = "revoked",
    Unreachable = "unreachable"
});

pub struct NewConnection<'a> {
    pub provider: &'a str,
    pub name: &'a str,
    pub credentials: &'a Secret,
    pub hint: &'a str,
    pub allowed_models: &'a [String],
    pub groups: &'a [String],
    pub managed: bool,
}

/// What an administrator can change on a connection. `None` keeps the value.
#[derive(Default)]
pub struct ConnectionChange<'a> {
    pub name: Option<&'a str>,
    pub credentials: Option<(&'a Secret, &'a str)>,
    pub allowed_models: Option<&'a [String]>,
    pub groups: Option<&'a [String]>,
}

const COLUMNS: &str = "id, provider, name, hint, allowed_models, groups, is_default, created_at,
    updated_at, managed, state, detail, checked_at";

fn read_row(row: &Row<'_>) -> rusqlite::Result<CompanyConnection> {
    let list = |index| -> rusqlite::Result<Vec<String>> {
        let text: String = row.get(index)?;
        serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                index,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    };
    Ok(CompanyConnection {
        id: row.get(0)?,
        provider: row.get(1)?,
        name: row.get(2)?,
        hint: row.get(3)?,
        // A damaged list must not read as "everyone": it is an error.
        allowed_models: list(4)?,
        groups: list(5)?,
        is_default: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        managed: row.get(9)?,
        state: row.get(10)?,
        detail: row.get(11)?,
        checked_at: row.get(12)?,
    })
}

impl Store {
    /// Company connections, the default one first.
    pub fn connections(&self) -> Result<Vec<CompanyConnection>> {
        self.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS} FROM connections ORDER BY is_default DESC, id"
            ))?;
            let rows = query.query_map([], read_row)?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Makes the only managed connection equal to `wanted`. Its identifier is
    /// kept, because conversations and usage refer to it.
    pub fn impose_connection(&self, wanted: Option<&NewConnection<'_>>) -> Result<()> {
        let managed = self.connections()?.into_iter().find(|c| c.managed);
        match (managed, wanted) {
            (Some(old), Some(new)) if old.provider == new.provider => {
                let change = ConnectionChange {
                    name: Some(new.name),
                    credentials: Some((new.credentials, new.hint)),
                    allowed_models: Some(new.allowed_models),
                    groups: Some(new.groups),
                };
                self.change_connection(old.id, new.provider, &change)?;
            }
            (old, new) => {
                if let Some(old) = old {
                    self.delete_connection(old.id)?;
                }
                if let Some(new) = new {
                    self.add_connection(new)?;
                }
            }
        }
        Ok(())
    }

    /// The first connection becomes the default one.
    pub fn add_connection(&self, new: &NewConnection<'_>) -> Result<i64> {
        let sealed = self.keys.seal(
            &place(COMPANY, new.provider),
            new.credentials.expose().as_bytes(),
        )?;
        let models = serde_json::to_string(new.allowed_models)?;
        let groups = serde_json::to_string(new.groups)?;
        self.write(|db| {
            db.execute(
                "INSERT INTO connections (provider, name, credentials_sealed, hint,
                     allowed_models, groups, managed, is_default, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                     NOT EXISTS (SELECT 1 FROM connections WHERE is_default), ?8, ?8)",
                (
                    new.provider,
                    new.name,
                    sealed,
                    new.hint,
                    models,
                    groups,
                    new.managed,
                    now(),
                ),
            )?;
            Ok(db.last_insert_rowid())
        })
    }

    /// Returns false when there is no such connection. New credentials must be
    /// for the same provider.
    pub fn change_connection(
        &self,
        id: i64,
        provider: &str,
        change: &ConnectionChange<'_>,
    ) -> Result<bool> {
        let sealed = change
            .credentials
            .map(|(secret, _)| {
                self.keys
                    .seal(&place(COMPANY, provider), secret.expose().as_bytes())
            })
            .transpose()?;
        let list = |list: Option<&[String]>| list.map(serde_json::to_string).transpose();
        let (models, groups) = (list(change.allowed_models)?, list(change.groups)?);
        self.write(|db| {
            let changed = db.execute(
                "UPDATE connections SET name = coalesce(?3, name),
                     credentials_sealed = coalesce(?4, credentials_sealed),
                     hint = coalesce(?5, hint),
                     allowed_models = coalesce(?6, allowed_models),
                     groups = coalesce(?7, groups),
                     state = iif(?4 IS NULL, state, 'ok'),
                     detail = iif(?4 IS NULL, detail, ''),
                     updated_at = ?8
                 WHERE id = ?1 AND provider = ?2",
                (
                    id,
                    provider,
                    change.name,
                    sealed,
                    change.credentials.map(|(_, hint)| hint),
                    models,
                    groups,
                    now(),
                ),
            )?;
            Ok(changed == 1)
        })
    }

    /// Returns false when there is no such connection.
    pub fn set_default_connection(&self, id: i64) -> Result<bool> {
        self.write(|db| {
            let exists = db
                .prepare("SELECT 1 FROM connections WHERE id = ?1")?
                .exists([id])?;
            if exists {
                db.execute("UPDATE connections SET is_default = 0 WHERE is_default", [])?;
                db.execute("UPDATE connections SET is_default = 1 WHERE id = ?1", [id])?;
            }
            Ok(exists)
        })
    }

    /// Another connection becomes the default one when needed. Returns false
    /// when there is no such connection.
    pub fn delete_connection(&self, id: i64) -> Result<bool> {
        self.write(|db| {
            let deleted = db.execute("DELETE FROM connections WHERE id = ?1", [id])?;
            db.execute(
                "UPDATE connections SET is_default = 1
                 WHERE id = (SELECT min(id) FROM connections)
                     AND NOT EXISTS (SELECT 1 FROM connections WHERE is_default)",
                [],
            )?;
            Ok(deleted == 1)
        })
    }

    pub fn connection_credentials(&self, id: i64) -> Result<Option<Secret>> {
        let row: Option<(String, Vec<u8>)> = self.read(|db| {
            Ok(db
                .query_row(
                    "SELECT provider, credentials_sealed FROM connections WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?)
        })?;
        row.map(|(provider, sealed)| {
            let text = self.keys.open_text(&place(COMPANY, provider), &sealed)?;
            Ok(Secret::new(text))
        })
        .transpose()
    }

    /// Remembers how the provider answered, for the administrators. `detail`
    /// must not contain user content.
    pub fn note_contract_state(&self, id: i64, state: ContractState, detail: &str) -> Result<()> {
        self.write(|db| {
            // Most answers change nothing: one write an hour is enough.
            db.execute(
                "UPDATE connections SET state = ?2, detail = ?3, checked_at = ?4
                 WHERE id = ?1 AND (state <> ?2 OR detail <> ?3
                     OR checked_at IS NULL OR checked_at < ?4 - 3600)",
                (id, state, detail, now()),
            )?;
            Ok(())
        })
    }

    /// Providers for which the user stored an account of their own.
    pub fn personal_accounts(&self, username: &str) -> Result<Vec<String>> {
        self.read(|db| {
            let mut query = db.prepare(
                "SELECT provider FROM personal_accounts WHERE username = ?1 ORDER BY provider",
            )?;
            let rows = query.query_map([username], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn personal_credentials(&self, username: &str, provider: &str) -> Result<Option<Secret>> {
        let sealed: Option<Vec<u8>> = self.read(|db| {
            Ok(db
                .query_row(
                    "SELECT credentials_sealed FROM personal_accounts
                     WHERE username = ?1 AND provider = ?2",
                    (username, provider),
                    |r| r.get(0),
                )
                .optional()?)
        })?;
        sealed
            .map(|sealed| {
                let text = self
                    .keys
                    .open_text(&personal_place(username, provider), &sealed)?;
                Ok(Secret::new(text))
            })
            .transpose()
    }

    pub fn save_personal_account(
        &self,
        username: &str,
        provider: &str,
        credentials: &Secret,
    ) -> Result<()> {
        let place = personal_place(username, provider);
        let sealed = self.keys.seal(&place, credentials.expose().as_bytes())?;
        self.write(|db| {
            db.execute(
                "INSERT OR REPLACE INTO personal_accounts VALUES (?1, ?2, ?3, ?4)",
                (username, provider, sealed, now()),
            )?;
            Ok(())
        })
    }

    pub fn delete_personal_account(&self, username: &str, provider: &str) -> Result<()> {
        self.write(|db| {
            db.execute(
                "DELETE FROM personal_accounts WHERE username = ?1 AND provider = ?2",
                (username, provider),
            )?;
            Ok(())
        })
    }

    /// How many employees stored an account of their own, per provider.
    pub fn count_personal_accounts(&self) -> Result<BTreeMap<String, i64>> {
        self.read(|db| {
            let mut query =
                db.prepare("SELECT provider, count(*) FROM personal_accounts GROUP BY provider")?;
            let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }
}

fn personal_place(username: &str, provider: &str) -> String {
    place(
        PERSONAL,
        format!("{}/{provider}", username.to_ascii_lowercase()),
    )
}
