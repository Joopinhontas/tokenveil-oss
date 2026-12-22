//! Versioned schema, with a backup before every upgrade.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::backup::Progress;
use rusqlite::{Connection, TransactionBehavior};

use super::{connect, create_private, io_error, now, DbError, Result};

/// Applied in order. A released migration never changes: add a new file.
const MIGRATIONS: &[&str] = &[
    include_str!("migrations/0001_initial.sql"),
    include_str!("migrations/0002_shared_conversations.sql"),
    include_str!("migrations/0003_tools.sql"),
    include_str!("migrations/0004_connectors.sql"),
    include_str!("migrations/0005_leavers_and_lists.sql"),
    include_str!("migrations/0006_memory.sql"),
    include_str!("migrations/0007_same_person.sql"),
    include_str!("migrations/0008_copied_files.sql"),
    include_str!("migrations/0009_attached_files.sql"),
    include_str!("migrations/0010_api_sessions.sql"),
];
const KEPT_BACKUPS: usize = 5;
const BACKUP_PREFIX: &str = "before-upgrade-";

pub fn upgrade(connection: &mut Connection, database: &Path, backups: &Path) -> Result<()> {
    upgrade_with(connection, database, backups, MIGRATIONS)
}

/// Refuses a schema that this version cannot read as it is.
pub fn check_current(connection: &Connection) -> Result<()> {
    match version(connection)?.cmp(&MIGRATIONS.len()) {
        Ordering::Less => Err(DbError::TooOld),
        Ordering::Equal => Ok(()),
        Ordering::Greater => Err(DbError::TooNew),
    }
}

pub fn check_integrity(connection: &Connection) -> Result<()> {
    let verdict: String = connection.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if verdict == "ok" {
        Ok(())
    } else {
        Err(DbError::Damaged)
    }
}

fn version(connection: &Connection) -> Result<usize> {
    let version: u32 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    Ok(version as usize)
}

fn upgrade_with(
    connection: &mut Connection,
    database: &Path,
    backups: &Path,
    migrations: &[&str],
) -> Result<()> {
    let version = version(connection)?;
    if version > migrations.len() {
        return Err(DbError::TooNew);
    }
    if version == migrations.len() {
        return Ok(());
    }
    if version == 0 {
        return apply(connection, version, migrations);
    }

    check_integrity(connection)?;
    let backup = back_up(connection, backups, version)?;
    tracing::info!(backup = %backup.display(), "database backed up before upgrade");
    if let Err(reason) = apply(connection, version, migrations) {
        restore(connection, database, &backup)?;
        // Identical to the database now in place. A supervisor restarts the
        // server again and again: copies would fill the disk.
        fs::remove_file(&backup).map_err(io_error(&backup))?;
        return Err(DbError::Upgrade(Box::new(reason)));
    }
    prune(backups)
}

fn apply(connection: &mut Connection, version: usize, migrations: &[&str]) -> Result<()> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Exclusive)?;
    for migration in &migrations[version..] {
        transaction.execute_batch(migration)?;
    }
    transaction.pragma_update(None, "user_version", migrations.len() as i64)?;
    if transaction
        .prepare("PRAGMA foreign_key_check")?
        .exists([])?
    {
        return Err(DbError::Damaged);
    }
    transaction.commit()?;
    Ok(())
}

fn back_up(connection: &Connection, directory: &Path, version: usize) -> Result<PathBuf> {
    fs::create_dir_all(directory).map_err(io_error(directory))?;
    // Milliseconds keep two attempts apart, and names sort by age.
    let stamp = (now() * 1000.0) as u64;
    let path = directory.join(format!("{BACKUP_PREFIX}{stamp}-v{version}.db"));
    create_private(&path)?;
    connection.backup("main", &path, None::<fn(Progress)>)?;
    Ok(path)
}

/// The failed transaction is already rolled back. The copy also undoes what a
/// transaction does not cover, such as an interrupted journal.
fn restore(connection: &mut Connection, database: &Path, backup: &Path) -> Result<()> {
    *connection = Connection::open_in_memory()?;
    for suffix in ["-wal", "-shm"] {
        let mut journal = database.as_os_str().to_owned();
        journal.push(suffix);
        let _ = fs::remove_file(journal);
    }
    let draft = database.with_extension("restoring");
    let _ = fs::remove_file(&draft);
    fs::copy(backup, &draft).map_err(io_error(&draft))?;
    fs::rename(&draft, database).map_err(io_error(database))?;
    *connection = connect(database)?;
    Ok(())
}

fn prune(directory: &Path) -> Result<()> {
    let mut backups: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(io_error(directory))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(BACKUP_PREFIX))
        })
        .collect();
    backups.sort();
    let excess = backups.len().saturating_sub(KEPT_BACKUPS);
    for path in &backups[..excess] {
        fs::remove_file(path).map_err(io_error(path))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "CREATE TABLE note (text TEXT NOT NULL);";
    const V2: &str = "ALTER TABLE note ADD COLUMN extra TEXT;";
    const BROKEN: &str = "UPDATE note SET text = 'lost'; SELECT * FROM missing;";

    struct Instance {
        dir: tempfile::TempDir,
        connection: Connection,
    }

    impl Instance {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let connection = connect(&dir.path().join("t.db")).unwrap();
            let mut instance = Self { dir, connection };
            instance.upgrade(&[V1]).unwrap();
            instance
                .connection
                .execute("INSERT INTO note VALUES ('kept')", [])
                .unwrap();
            instance
        }

        fn upgrade(&mut self, migrations: &[&str]) -> Result<()> {
            let (database, backups) = (self.dir.path().join("t.db"), self.backups());
            upgrade_with(&mut self.connection, &database, &backups, migrations)
        }

        fn backups(&self) -> PathBuf {
            self.dir.path().join("backups")
        }

        fn notes(&self) -> Vec<String> {
            let mut query = self.connection.prepare("SELECT text FROM note").unwrap();
            let rows = query.query_map([], |r| r.get(0)).unwrap();
            rows.map(|r| r.unwrap()).collect()
        }
    }

    #[test]
    fn upgrade_makes_a_backup_that_holds_the_old_data() {
        let mut instance = Instance::new();
        assert!(!instance.backups().exists(), "a new database needs none");
        instance.upgrade(&[V1, V2]).unwrap();
        assert_eq!(version(&instance.connection).unwrap(), 2);
        assert_eq!(instance.notes(), ["kept"]);
        let backup = fs::read_dir(instance.backups()).unwrap().next().unwrap();
        let old = Connection::open(backup.unwrap().path()).unwrap();
        let text: String = old
            .query_row("SELECT * FROM note", [], |r| r.get(0))
            .unwrap();
        assert_eq!(text, "kept");
    }

    /// What was written before conversations could be shared is private, and
    /// belongs to the one who had it.
    #[test]
    fn older_messages_get_their_author() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let backups = dir.path().join("backups");
        let mut db = connect(&path).unwrap();
        upgrade_with(&mut db, &path, &backups, &MIGRATIONS[..1]).unwrap();
        db.execute_batch(
            "INSERT INTO users (username, source, created_at) VALUES ('Bob', 'local', 1.0);
             INSERT INTO conversations (username, title_sealed, created_at)
                 VALUES ('bob', x'00', 1.0);
             INSERT INTO messages (conversation_id, role, content_sealed, clear, created_at)
                 VALUES (1, 'user', x'00', 0, 1.0), (1, 'assistant', x'00', 0, 1.0);",
        )
        .unwrap();
        upgrade(&mut db, &path, &backups).unwrap();
        let count = |sql: &str| -> i64 { db.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(
            count("SELECT count(*) FROM messages WHERE author = 'BOB'"),
            2
        );
        assert_eq!(count("SELECT sum(shared) FROM conversations"), 0);
    }

    /// Nobody is put outside by the upgrade itself: who had not signed in for
    /// a while keeps the time that the settings give from now on.
    #[test]
    fn the_upgrade_to_leavers_keeps_everybody_in() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let backups = dir.path().join("backups");
        let mut db = connect(&path).unwrap();
        upgrade_with(&mut db, &path, &backups, &MIGRATIONS[..4]).unwrap();
        let month_ago = now() - 30.0 * 86_400.0;
        db.execute(
            "INSERT INTO users (username, source, created_at, last_login_at) VALUES
                 ('local', 'local', ?1, ?1), ('ldap', 'ldap', ?1, ?1), ('sso', 'oidc', ?1, ?1),
                 ('never', 'oidc', ?1, NULL)",
            [month_ago],
        )
        .unwrap();
        upgrade(&mut db, &path, &backups).unwrap();
        let recent = "SELECT count(*) FROM users WHERE source <> 'local' AND closed IS NULL
                          AND confirmed_at > ?1";
        let count: i64 = db.query_row(recent, [now() - 60.0], |r| r.get(0)).unwrap();
        assert_eq!(count, 3);
        let local = "SELECT count(*) FROM users WHERE confirmed_at IS NULL AND closed IS NULL";
        let count: i64 = db.query_row(local, [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn failed_upgrade_restores_the_previous_state() {
        let mut instance = Instance::new();
        let error = instance.upgrade(&[V1, V2, BROKEN]).unwrap_err();
        assert!(matches!(error, DbError::Upgrade(_)), "{error}");
        assert_eq!(version(&instance.connection).unwrap(), 1);
        assert_eq!(instance.notes(), ["kept"]);
        let left = fs::read_dir(instance.backups()).unwrap().count();
        assert_eq!(left, 0, "a restart loop must not fill the disk");
        // The fixed version can then be installed.
        instance.upgrade(&[V1, V2]).unwrap();
        assert_eq!(instance.notes(), ["kept"]);
    }

    #[test]
    fn older_version_refuses_a_newer_database() {
        let mut instance = Instance::new();
        instance.upgrade(&[V1, V2]).unwrap();
        assert!(matches!(instance.upgrade(&[V1]), Err(DbError::TooNew)));
    }

    #[test]
    fn old_backups_are_removed() {
        let mut instance = Instance::new();
        let mut migrations = vec![V1];
        for _ in 0..KEPT_BACKUPS + 2 {
            migrations.push("CREATE TABLE IF NOT EXISTS other (x);");
            instance.upgrade(&migrations).unwrap();
        }
        assert_eq!(
            fs::read_dir(instance.backups()).unwrap().count(),
            KEPT_BACKUPS
        );
    }
}
