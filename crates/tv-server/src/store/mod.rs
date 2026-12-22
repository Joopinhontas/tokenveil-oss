//! Encrypted SQLite storage.
//!
//! One connection behind a mutex: statements take microseconds, and SQLite
//! allows a single writer anyway. Nothing slow (detection, password hashing,
//! network) ever runs while it is held.

mod accounts;
mod connections;
mod connectors;
mod conversations;
mod gateway;
mod journal;
mod keys;
mod knowledge;
mod memory;
mod migrate;
mod preferences;
mod projects;
mod prune;
mod rotation;
mod shares;
mod sharing;
mod standing;
mod tenants;
mod term_lists;
mod terms;
mod tools;

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::watch;
use tv_core::SessionError;

pub use accounts::{ExternalLogin, OidcLogin, OidcRefusal, Opening, Role, Source, User};
pub use connections::{CompanyConnection, ConnectionChange, ContractState, NewConnection};
pub use connectors::{NewServer, Review, ServerChange};
pub use conversations::{
    Basis, Conversation, ConversationChange, LeftOut, Marks, Message, Reach, Reply, Thread,
    PERSONAL,
};
pub use journal::{AuditEntry, AuditEvent, UsageGroup, UsageRecord, UsageRow, ANONYMIZE};
pub use keys::{ApiKey, KeyRefusal};
pub use knowledge::{estimate_tokens, Item, NewItem, ProjectContent, Used};
pub use memory::{Line, MemoryRefusal, Past, Said as Note, MOST_LINES};
pub use projects::{Project, ProjectChange, ProjectRefusal, ProjectRules, Right};
pub use rotation::rotate_master_key;
pub use shares::{CopiedFile, NewShare, Share};
pub use sharing::{Member, Ownership, Sharing};
pub use standing::{Closed, Left, Seen, Trust};
pub use tenants::Tenant;
pub use term_lists::ListTerms;
pub use terms::{CustomTerm, NewTerm};

use crate::crypto::{create_key_file, CryptoError, Keyring};
use crate::veil::RulesCache;

/// Database file, in the data directory.
pub const DATABASE: &str = "tokenveil.db";
/// Generated master key, in the data directory.
pub const MASTER_KEY: &str = "master.key";
/// Directory of the automatic backups, in the data directory.
pub const BACKUPS: &str = "backups";
const LOCK: &str = "tokenveil.lock";
const KEY_CHECK: &str = "key_check";
const SETTING: &str = "settings.value_sealed";
/// Mapping of a gateway or editor conversation nobody continued for 30 days.
const IDLE_SESSION_SECONDS: f64 = 30.0 * 86_400.0;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Storage failure. Messages never contain a stored value.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    #[error("stored data is malformed")]
    Malformed(#[from] serde_json::Error),
    #[error("cannot access {}: {reason}", .path.display())]
    Io {
        path: PathBuf,
        reason: std::io::Error,
    },
    #[error("the data directory {} is already used by another TokenVeil process", .0.display())]
    InUse(PathBuf),
    #[error("there is no TokenVeil database in {}", .0.display())]
    NotInstalled(PathBuf),
    #[error(
        "the master key {} does not match this database: \
         put back the key that was used with it", .0.display()
    )]
    WrongKey(PathBuf),
    #[error(
        "the database exists but its master key {} is missing: \
         put the key back, a new one could not read the data", .0.display()
    )]
    MissingKey(PathBuf),
    #[error("this database was written by a newer version of TokenVeil")]
    TooNew,
    #[error("this database must be upgraded first: start the server once")]
    TooOld,
    #[error("the database upgrade failed and the previous state was restored: {0}")]
    Upgrade(Box<DbError>),
    #[error("the database is damaged")]
    Damaged,
    #[error(transparent)]
    Session(#[from] SessionError),
    /// What a message was prepared with is no longer true.
    #[error("the project changed while a message was being prepared")]
    ProjectChanged,
    #[error("the memory changed while a message was being prepared")]
    MemoryChanged,
}

impl From<DbError> for tv_core::StoreError {
    fn from(error: DbError) -> Self {
        match error {
            DbError::Session(error) => Self::Session(error),
            other => Self::Unavailable(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, DbError>;

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> DbError + '_ {
    move |reason| DbError::Io {
        path: path.to_owned(),
        reason,
    }
}

/// Seconds since 1970, the time format of the whole API.
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// Exclusive use of a data directory, released on drop. The server holds it
/// while it runs; take it before replacing files of the directory.
#[derive(Debug)]
pub struct DirectoryLock {
    _file: File,
}

impl DirectoryLock {
    pub fn acquire(data_dir: &Path) -> std::result::Result<Self, DbError> {
        let path = data_dir.join(LOCK);
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(io_error(&path))?;
        file.try_lock()
            .map_err(|_| DbError::InUse(data_dir.to_owned()))?;
        Ok(Self { _file: file })
    }
}

pub(crate) struct Store {
    connection: Mutex<Connection>,
    keys: Keyring,
    data_dir: PathBuf,
    key_file: PathBuf,
    /// Grows whenever somebody may have lost the right to read something.
    rights: watch::Sender<u64>,
    trust: Mutex<Trust>,
    /// What is masked, ready to use. Emptied when a term changes.
    pub(crate) rules: RulesCache,
    _lock: Option<DirectoryLock>,
}

impl Store {
    /// Opens the data directory, and creates what is missing: directory,
    /// master key, database. An older database is upgraded after a backup.
    pub fn open(data_dir: &Path, key_file: Option<&Path>) -> Result<Self> {
        if !data_dir.exists() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(data_dir)
                .map_err(io_error(data_dir))?;
        }
        let lock = DirectoryLock::acquire(data_dir)?;
        let database = data_dir.join(DATABASE);
        let key_path = key_path(data_dir, key_file);
        if !key_path.exists() {
            if database.exists() {
                return Err(DbError::MissingKey(key_path));
            }
            // A missing external key is a deployment mistake: creating one
            // there would hide it until the secret is mounted.
            if key_file.is_none() {
                create_key_file(&key_path)?;
            }
        }
        let keys = Keyring::read(&key_path)?;

        let mut connection = connect(&database)?;
        migrate::upgrade(&mut connection, &database, &data_dir.join(BACKUPS))?;
        let store = Self {
            connection: Mutex::new(connection),
            keys,
            data_dir: data_dir.to_owned(),
            key_file: key_path,
            rights: watch::Sender::default(),
            trust: Mutex::default(),
            rules: RulesCache::default(),
            _lock: Some(lock),
        };
        store.check_key()?;
        if store.keys.has_older_keys() {
            store.reencrypt()?;
        }
        Ok(store)
    }

    /// Opens an existing instance for reading only, even while a server runs.
    pub fn inspect(data_dir: &Path, key_file: Option<&Path>) -> Result<Self> {
        let database = data_dir.join(DATABASE);
        if !database.exists() {
            return Err(DbError::NotInstalled(data_dir.to_owned()));
        }
        let key_path = key_path(data_dir, key_file);
        if !key_path.exists() {
            return Err(DbError::MissingKey(key_path));
        }
        let connection = Connection::open_with_flags(
            &database,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        migrate::check_current(&connection)?;
        let store = Self {
            connection: Mutex::new(connection),
            keys: Keyring::read(&key_path)?,
            data_dir: data_dir.to_owned(),
            key_file: key_path,
            rights: watch::Sender::default(),
            trust: Mutex::default(),
            rules: RulesCache::default(),
            _lock: None,
        };
        store.check_key()?;
        Ok(store)
    }

    fn check_key(&self) -> Result<()> {
        let place = place("meta.value", KEY_CHECK);
        let sealed: Option<Vec<u8>> = self.read(|db| {
            Ok(db
                .query_row("SELECT value FROM meta WHERE key = ?1", [KEY_CHECK], |r| {
                    r.get(0)
                })
                .optional()?)
        })?;
        match sealed {
            Some(sealed) => self
                .keys
                .open(&place, &sealed)
                .map(drop)
                .map_err(|_| DbError::WrongKey(self.key_file.clone())),
            None => {
                let sealed = self.keys.seal(&place, b"ok")?;
                self.write(|db| {
                    db.execute("INSERT INTO meta VALUES (?1, ?2)", (KEY_CHECK, sealed))?;
                    Ok(())
                })
            }
        }
    }

    /// Whether the key sits beside the database, which protects copies of the
    /// database alone but not a theft of the whole volume.
    pub fn key_is_beside_database(&self) -> bool {
        self.key_file.parent() == Some(&self.data_dir)
    }

    /// The database answers.
    pub fn ping(&self) -> Result<()> {
        self.read(|db| Ok(db.query_row("SELECT count(*) FROM meta", [], |_| Ok(()))?))
    }

    /// Full consistency check of the file. Reads everything.
    pub fn check_integrity(&self) -> Result<()> {
        self.read(migrate::check_integrity)
    }

    /// When the newest backup file was written.
    pub fn last_backup(&self) -> Option<SystemTime> {
        fs::read_dir(self.data_dir.join(BACKUPS))
            .ok()?
            .filter_map(|entry| entry.ok()?.metadata().ok()?.modified().ok())
            .max()
    }

    /// Deletes what has expired.
    pub fn purge_expired(&self) -> Result<()> {
        self.write(|db| {
            let now = now();
            db.execute("DELETE FROM web_sessions WHERE expires_at < ?1", [now])?;
            db.execute(
                "UPDATE mapping_shares SET mapping_sealed = NULL, files_sealed = NULL
                 WHERE expires_at < ?1",
                [now],
            )?;
            db.execute(
                "DELETE FROM gateway_sessions WHERE updated_at < ?1",
                [now - IDLE_SESSION_SECONDS],
            )?;
            Ok(())
        })
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.read(|db| self.setting_in(db, key))
    }

    /// The same inside a transaction.
    fn setting_in<T: DeserializeOwned>(&self, db: &Connection, key: &str) -> Result<Option<T>> {
        let sealed: Option<Vec<u8>> = db
            .prepare_cached("SELECT value_sealed FROM settings WHERE key = ?1")?
            .query_row([key], |r| r.get(0))
            .optional()?;
        sealed
            .map(|sealed| {
                let clear = self.keys.open(&place(SETTING, key), &sealed)?;
                Ok(serde_json::from_slice(&clear)?)
            })
            .transpose()
    }

    pub fn save_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.write(|db| self.save_setting_in(db, key, value))
    }

    fn save_setting_in<T: Serialize>(
        &self,
        db: &Transaction<'_>,
        key: &str,
        value: &T,
    ) -> Result<()> {
        let clear = zeroize::Zeroizing::new(serde_json::to_vec(value)?);
        let sealed = self.keys.seal(&place(SETTING, key), &clear)?;
        db.execute(
            "INSERT OR REPLACE INTO settings VALUES (?1, ?2)",
            (key, sealed),
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.write(|db| {
            db.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            Ok(())
        })
    }

    /// Tells whoever keeps something open to check that they still may. A check
    /// made from then on sees what changed after this number.
    pub fn rights(&self) -> watch::Receiver<u64> {
        self.rights.subscribe()
    }

    /// To call inside the transaction that takes a right away: the database is
    /// held, so those who are told wait for the outcome.
    fn rights_changed(&self, _: &Transaction<'_>) {
        self.rights.send_modify(|count| *count += 1);
    }

    /// To call inside every transaction that changes what is masked, before it
    /// ends: what is read from then on is the new state.
    fn terms_changed(&self, _: &Transaction<'_>) {
        self.rules.forget();
    }

    fn trust_cell(&self) -> MutexGuard<'_, Trust> {
        self.trust.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // Every change is a transaction, rolled back on panic: the connection
        // is always usable.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn read<T>(&self, query: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        query(&self.lock())
    }

    fn write<T>(&self, change: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = change(&transaction)?;
        transaction.commit()?;
        Ok(result)
    }
}

/// Where a sealed value belongs. `rotation::SEALED` must list every column.
fn place(column: &str, id: impl std::fmt::Display) -> String {
    format!("{column}:{id}")
}

fn key_path(data_dir: &Path, key_file: Option<&Path>) -> PathBuf {
    key_file.map_or_else(|| data_dir.join(MASTER_KEY), Path::to_owned)
}

fn connect(path: &Path) -> Result<Connection> {
    if !path.exists() {
        create_private(path)?;
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "journal_mode", "wal")?;
    connection.pragma_update(None, "foreign_keys", true)?;
    // Deleted conversations must not stay readable in free pages.
    connection.pragma_update(None, "secure_delete", true)?;
    Ok(connection)
}

fn create_private(path: &Path) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map(drop)
        .map_err(io_error(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(dir: &Path) -> Result<Store> {
        Store::open(&dir.join("data"), None)
    }

    #[test]
    fn settings_are_encrypted_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path()).unwrap();
        store.save_setting("ldap", &"fictitious-bind").unwrap();
        drop(store);
        for entry in fs::read_dir(dir.path().join("data")).unwrap() {
            let path = entry.unwrap().path();
            let content = fs::read(&path).unwrap();
            assert!(
                !content.windows(15).any(|w| w == b"fictitious-bind"),
                "{}",
                path.display()
            );
        }
        let store = open(dir.path()).unwrap();
        let value: Option<String> = store.setting("ldap").unwrap();
        assert_eq!(value.unwrap(), "fictitious-bind");
        assert_eq!(store.setting::<String>("other").unwrap(), None);
    }

    #[test]
    fn one_server_per_directory_but_inspection_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        assert!(matches!(
            Store::inspect(&data, None),
            Err(DbError::NotInstalled(_))
        ));
        let store = open(dir.path()).unwrap();
        assert!(matches!(open(dir.path()), Err(DbError::InUse(_))));
        store.save_setting("k", &1).unwrap();
        let reader = Store::inspect(&data, None).unwrap();
        assert_eq!(reader.setting::<i32>("k").unwrap(), Some(1));
        assert!(reader.save_setting("k", &2).is_err());
    }

    #[test]
    fn lost_or_wrong_key_stops_the_start_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        drop(open(dir.path()).unwrap());
        let key = dir.path().join("data").join(MASTER_KEY);
        let saved = fs::read(&key).unwrap();
        fs::remove_file(&key).unwrap();
        assert!(matches!(open(dir.path()), Err(DbError::MissingKey(_))));
        assert!(!key.exists(), "no new key may be created");
        create_key_file(&key).unwrap();
        assert!(matches!(open(dir.path()), Err(DbError::WrongKey(_))));
        fs::write(&key, saved).unwrap();
        open(dir.path()).unwrap();
    }

    #[test]
    fn missing_external_key_is_not_created() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("secret");
        assert!(Store::open(&dir.path().join("data"), Some(&key)).is_err());
        assert!(!key.exists());
    }

    #[test]
    fn rotation_replaces_the_key_and_keeps_the_data() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let store = open(dir.path()).unwrap();
        store.save_setting("k", &"kept").unwrap();
        assert!(matches!(rotate_master_key(&data), Err(DbError::InUse(_))));
        drop(store);
        let before = fs::read_to_string(data.join(MASTER_KEY)).unwrap();
        rotate_master_key(&data).unwrap();
        let after = fs::read_to_string(data.join(MASTER_KEY)).unwrap();
        assert_ne!(before, after);
        assert_eq!(after.lines().count(), 1);
        let store = open(dir.path()).unwrap();
        assert_eq!(store.setting::<String>("k").unwrap().unwrap(), "kept");
    }

    /// A sealed column missing from the rotation list would be unreadable
    /// once the old key is forgotten.
    #[test]
    fn rotation_covers_every_sealed_column() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path()).unwrap();
        let columns: Vec<(String, String)> = store
            .read(|db| {
                let mut query = db.prepare(
                    "SELECT t.name, c.name FROM sqlite_schema t, pragma_table_info(t.name) c
                     WHERE t.type = 'table' AND c.name LIKE '%\\_sealed' ESCAPE '\\'",
                )?;
                let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            })
            .unwrap();
        assert!(columns.len() > 8);
        for (table, column) in columns {
            assert!(
                rotation::SEALED
                    .iter()
                    .any(|(t, c, _)| (*t, *c) == (table.as_str(), column.as_str())),
                "{table}.{column}"
            );
        }
    }
}
