//! Connectors: their servers, the tools that were reviewed, and the accounts
//! of the users there.

use rusqlite::{Connection, OptionalExtension, Row, Transaction};
use url::Url;
use zeroize::Zeroizing;

use super::{now, place, DbError, Result, Store};
use crate::connectors::definition::{Definition, MOST};
use crate::connectors::oauth::{Account, Client};
use crate::connectors::{Auth, Server};
use crate::settings::Secret;

const KEY: &str = "connectors.key_sealed";
const CLIENT: &str = "connectors.client_sealed";
const DEFINITION: &str = "connector_tools.definition_sealed";
const TOKENS: &str = "connector_accounts.tokens_sealed";

/// Tools remembered for one connector.
const MOST_KNOWN: i64 = 2 * MOST as i64;

/// A server to add.
pub struct NewServer {
    pub name: String,
    pub url: Url,
    pub auth: Auth,
    pub private_hosts: Vec<String>,
    pub key: Option<Secret>,
    pub client: Client,
}

/// What an administrator changes. The address is not in the list: what was
/// reviewed and the accounts belong to it.
#[derive(Default)]
pub struct ServerChange {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub real_values: Option<bool>,
    pub private_hosts: Option<Vec<String>>,
    pub key: Option<Secret>,
    pub client: Option<Client>,
}

/// A tool that a server described, and what an administrator says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewed {
    /// The latest description.
    pub definition: Definition,
    /// This very description was read by an administrator.
    pub current: bool,
    /// Some description was.
    pub known: bool,
    pub usable: bool,
    pub reads: bool,
}

impl Reviewed {
    pub fn is_open(&self) -> bool {
        self.current && self.usable
    }
}

/// The answer of an administrator about a tool.
pub struct Review {
    pub tool: String,
    /// Digest of the description that they read.
    pub digest: String,
    pub usable: bool,
    pub reads: bool,
}

const COLUMNS: &str = "id, name, url, auth, enabled, real_values, private_hosts";

fn server(row: &Row<'_>) -> rusqlite::Result<(Server, String)> {
    let wrong = |index, text: &'static str| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            text.to_owned().into(),
        )
    };
    let url: String = row.get(2)?;
    let auth: String = row.get(3)?;
    let server = Server {
        id: row.get(0)?,
        name: row.get(1)?,
        url: Url::parse(&url).map_err(|_| wrong(2, "not an address"))?,
        auth: Auth::parse(&auth).ok_or_else(|| wrong(3, "unknown way to sign in"))?,
        enabled: row.get(4)?,
        real_values: row.get(5)?,
        private_hosts: Vec::new(),
    };
    Ok((server, row.get(6)?))
}

fn complete((server, hosts): (Server, String)) -> Result<Server> {
    Ok(Server {
        private_hosts: serde_json::from_str(&hosts)?,
        ..server
    })
}

/// Place of the tokens of one user. Their name is compared without its case.
fn account_place(id: i64, username: &str) -> String {
    place(TOKENS, format!("{id}/{}", username.to_ascii_lowercase()))
}

impl Store {
    pub fn connectors(&self) -> Result<Vec<Server>> {
        self.read(|db| {
            let mut query = db.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM connectors ORDER BY name COLLATE NOCASE, id"
            ))?;
            let servers = query.query_map([], server)?;
            servers.map(|row| complete(row?)).collect()
        })
    }

    pub fn connector(&self, id: i64) -> Result<Option<Server>> {
        self.read(|db| connector_in(db, id))
    }

    pub fn add_connector(&self, new: &NewServer) -> Result<i64> {
        self.write(|db| {
            db.execute(
                "INSERT INTO connectors (name, url, auth, private_hosts, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    &new.name,
                    new.url.as_str(),
                    new.auth.id(),
                    serde_json::to_string(&new.private_hosts)?,
                    now(),
                ),
            )?;
            let id = db.last_insert_rowid();
            if let Some(key) = &new.key {
                self.write_key(db, id, key)?;
            }
            self.write_client(db, id, &new.client)?;
            Ok(id)
        })
    }

    pub fn change_connector(&self, id: i64, change: &ServerChange) -> Result<bool> {
        self.write(|db| {
            let hosts = change.private_hosts.as_ref();
            let hosts = hosts.map(serde_json::to_string).transpose()?;
            let changed = db.execute(
                "UPDATE connectors SET name = coalesce(?2, name), enabled = coalesce(?3, enabled),
                     real_values = coalesce(?4, real_values),
                     private_hosts = coalesce(?5, private_hosts)
                 WHERE id = ?1",
                (id, &change.name, change.enabled, change.real_values, hosts),
            )?;
            if changed == 0 {
                return Ok(false);
            }
            if let Some(key) = &change.key {
                self.write_key(db, id, key)?;
            }
            if let Some(client) = &change.client {
                self.write_client(db, id, client)?;
            }
            Ok(true)
        })
    }

    /// Returns the accounts that were there, to revoke them.
    pub fn delete_connector(&self, id: i64) -> Result<Option<Vec<Account>>> {
        self.write(|db| {
            let accounts = self.accounts_where(db, "connector_id = ?1", id)?;
            let deleted = db.execute("DELETE FROM connectors WHERE id = ?1", [id])?;
            Ok((deleted > 0).then_some(accounts))
        })
    }

    fn write_key(&self, db: &Transaction<'_>, id: i64, key: &Secret) -> Result<()> {
        let sealed = self.keys.seal(&place(KEY, id), key.expose().as_bytes())?;
        db.execute(
            "UPDATE connectors SET key_sealed = ?2 WHERE id = ?1",
            (id, sealed),
        )?;
        Ok(())
    }

    fn write_client(&self, db: &Transaction<'_>, id: i64, client: &Client) -> Result<()> {
        let clear = Zeroizing::new(serde_json::to_vec(client)?);
        let sealed = self.keys.seal(&place(CLIENT, id), &clear)?;
        db.execute(
            "UPDATE connectors SET client_sealed = ?2 WHERE id = ?1",
            (id, sealed),
        )?;
        Ok(())
    }

    pub fn connector_key(&self, id: i64) -> Result<Option<Secret>> {
        self.read(|db| {
            let sealed: Option<Vec<u8>> = db
                .query_row(
                    "SELECT key_sealed FROM connectors WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let key = sealed.map(|sealed| self.keys.open_text(&place(KEY, id), &sealed));
            Ok(key.transpose()?.map(Secret::new))
        })
    }

    /// What this application is for the sign-in service of a connector.
    pub fn connector_client(&self, id: i64) -> Result<Client> {
        self.read(|db| {
            let sealed: Option<Vec<u8>> = db
                .query_row(
                    "SELECT client_sealed FROM connectors WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            match sealed {
                Some(sealed) => Ok(serde_json::from_slice(
                    &self.keys.open(&place(CLIENT, id), &sealed)?,
                )?),
                None => Ok(Client::default()),
            }
        })
    }

    pub fn save_connector_client(&self, id: i64, client: &Client) -> Result<()> {
        self.write(|db| self.write_client(db, id, client))
    }

    /// Keeps the latest description of every tool. One that this account does
    /// not see stays: others may see it. `by_admin` forgets those that nobody
    /// ever reviewed.
    pub fn record_tools(&self, id: i64, tools: &[Definition], by_admin: bool) -> Result<()> {
        self.write(|db| {
            if connector_in(db, id)?.is_none() {
                return Ok(());
            }
            if by_admin {
                let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
                db.execute(
                    "DELETE FROM connector_tools WHERE connector_id = ?1 AND reviewed IS NULL
                         AND name NOT IN (SELECT value FROM json_each(?2))",
                    (id, serde_json::to_string(&names)?),
                )?;
            }
            for tool in tools {
                let clear = serde_json::to_vec(tool)?;
                let sealed = self.keys.seal(&place(DEFINITION, id), &clear)?;
                db.execute(
                    // A server that invents names must not fill the disk.
                    "INSERT INTO connector_tools (connector_id, name, definition_sealed, digest)
                     SELECT ?1, ?2, ?3, ?4
                     WHERE (SELECT count(*) FROM connector_tools WHERE connector_id = ?1) < ?5
                         OR EXISTS (SELECT 1 FROM connector_tools
                                    WHERE connector_id = ?1 AND name = ?2)
                     ON CONFLICT (connector_id, name) DO UPDATE SET
                         definition_sealed = excluded.definition_sealed,
                         digest = excluded.digest
                     WHERE digest <> excluded.digest",
                    (id, &tool.name, sealed, &tool.digest, MOST_KNOWN),
                )?;
            }
            Ok(())
        })
    }

    pub fn connector_tools(&self, id: i64) -> Result<Vec<Reviewed>> {
        self.read(|db| self.tools_in(db, id))
    }

    fn tools_in(&self, db: &Connection, id: i64) -> Result<Vec<Reviewed>> {
        let mut query = db.prepare_cached(
            "SELECT definition_sealed, reviewed IS NOT NULL AND reviewed = digest,
                    reviewed IS NOT NULL, usable, reads
             FROM connector_tools WHERE connector_id = ?1 ORDER BY name",
        )?;
        let rows = query.query_map([id], |r| {
            let sealed: Vec<u8> = r.get(0)?;
            Ok((sealed, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        rows.map(|row| {
            let (sealed, current, known, usable, reads) = row?;
            let clear = self.keys.open(&place(DEFINITION, id), &sealed)?;
            Ok(Reviewed {
                definition: serde_json::from_slice(&clear)?,
                current,
                known,
                usable,
                reads,
            })
        })
        .collect()
    }

    /// Returns false when the tool is gone, or is not the one that was read.
    pub fn review_tool(&self, id: i64, review: &Review) -> Result<bool> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE connector_tools SET reviewed = ?3, usable = ?4, reads = ?5
                 WHERE connector_id = ?1 AND name = ?2 AND digest = ?3",
                (
                    id,
                    &review.tool,
                    &review.digest,
                    review.usable,
                    review.reads,
                ),
            )?;
            Ok(changed > 0)
        })
    }

    pub fn connector_account(&self, id: i64, username: &str) -> Result<Option<Account>> {
        self.read(|db| {
            let sealed: Option<Vec<u8>> = db
                .prepare_cached(
                    "SELECT tokens_sealed FROM connector_accounts
                     WHERE connector_id = ?1 AND username = ?2",
                )?
                .query_row((id, username), |r| r.get(0))
                .optional()?;
            sealed
                .map(|sealed| self.open_account(id, username, &sealed))
                .transpose()
        })
    }

    fn open_account(&self, id: i64, username: &str, sealed: &[u8]) -> Result<Account> {
        let clear = self.keys.open(&account_place(id, username), sealed)?;
        Ok(serde_json::from_slice(&clear)?)
    }

    /// When each connector of a user was connected.
    pub fn connected_since(&self, username: &str) -> Result<Vec<(i64, f64)>> {
        self.read(|db| {
            let mut query = db.prepare_cached(
                "SELECT connector_id, connected_at FROM connector_accounts WHERE username = ?1",
            )?;
            let rows = query.query_map([username], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Returns the account that was there before, to revoke it. An error when
    /// the connector or the user is gone.
    pub fn connect_account(
        &self,
        id: i64,
        username: &str,
        account: &Account,
    ) -> Result<Option<Account>> {
        self.write(|db| {
            let before = self.take_account(db, id, username)?;
            db.execute(
                "INSERT INTO connector_accounts VALUES (?1, ?2, ?3, ?4)",
                (
                    id,
                    username,
                    self.seal_account(id, username, account)?,
                    now(),
                ),
            )?;
            Ok(before)
        })
    }

    /// Replaces the tokens of an account that is still connected. Returns
    /// false when it was disconnected in the meantime.
    pub fn renew_account(&self, id: i64, username: &str, account: &Account) -> Result<bool> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE connector_accounts SET tokens_sealed = ?3
                 WHERE connector_id = ?1 AND username = ?2",
                (id, username, self.seal_account(id, username, account)?),
            )?;
            Ok(changed > 0)
        })
    }

    pub fn disconnect_account(&self, id: i64, username: &str) -> Result<Option<Account>> {
        self.write(|db| self.take_account(db, id, username))
    }

    fn take_account(
        &self,
        db: &Transaction<'_>,
        id: i64,
        username: &str,
    ) -> Result<Option<Account>> {
        let sealed: Option<Vec<u8>> = db
            .query_row(
                "DELETE FROM connector_accounts WHERE connector_id = ?1 AND username = ?2
                 RETURNING tokens_sealed",
                (id, username),
                |r| r.get(0),
            )
            .optional()?;
        sealed
            .map(|sealed| self.open_account(id, username, &sealed))
            .transpose()
    }

    fn seal_account(&self, id: i64, username: &str, account: &Account) -> Result<Vec<u8>> {
        let clear = Zeroizing::new(serde_json::to_vec(account)?);
        Ok(self.keys.seal(&account_place(id, username), &clear)?)
    }

    /// Every account of a user, to revoke them when the user is deleted.
    pub fn connector_accounts_of(&self, username: &str) -> Result<Vec<Account>> {
        self.read(|db| self.accounts_where(db, "username = ?1", username))
    }

    /// Takes every account of a user away.
    pub(super) fn take_accounts_of(
        &self,
        db: &Transaction<'_>,
        username: &str,
    ) -> Result<Vec<Account>> {
        let accounts = self.accounts_where(db, "username = ?1", username)?;
        db.execute(
            "DELETE FROM connector_accounts WHERE username = ?1",
            [username],
        )?;
        Ok(accounts)
    }

    fn accounts_where(
        &self,
        db: &Connection,
        condition: &str,
        value: impl rusqlite::ToSql,
    ) -> Result<Vec<Account>> {
        let mut query = db.prepare(&format!(
            "SELECT connector_id, username, tokens_sealed FROM connector_accounts
             WHERE {condition}"
        ))?;
        let rows = query.query_map([value], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (id, username, sealed) = row?;
            self.open_account(id, &username, &sealed)
        })
        .collect()
    }
}

fn connector_in(db: &Connection, id: i64) -> Result<Option<Server>> {
    db.prepare_cached(&format!("SELECT {COLUMNS} FROM connectors WHERE id = ?1"))?
        .query_row([id], server)
        .optional()?
        .map(complete)
        .transpose()
}

/// The connectors that a user turned on in a conversation, if they are open.
pub(super) fn chosen_connectors(db: &Connection, id: i64, username: &str) -> Result<Vec<i64>> {
    let mut query = db.prepare_cached(
        "SELECT connector_id FROM conversation_connectors
         JOIN connectors ON connectors.id = connector_id
         WHERE conversation_id = ?1 AND username = ?2 AND enabled ORDER BY connector_id",
    )?;
    let rows = query.query_map((id, username), |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Replaces that choice. Those that do not exist or are closed are ignored.
pub(super) fn choose_connectors(
    db: &Transaction<'_>,
    id: i64,
    username: &str,
    chosen: &[i64],
) -> Result<()> {
    db.execute(
        "DELETE FROM conversation_connectors WHERE conversation_id = ?1 AND username = ?2",
        (id, username),
    )?;
    db.execute(
        "INSERT INTO conversation_connectors (conversation_id, username, connector_id)
         SELECT ?1, ?2, id FROM connectors
         WHERE enabled AND id IN (SELECT value FROM json_each(?3))",
        (
            id,
            username,
            serde_json::to_string(chosen).map_err(DbError::from)?,
        ),
    )?;
    Ok(())
}
