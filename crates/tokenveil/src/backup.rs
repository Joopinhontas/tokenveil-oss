//! Backup and restore of the data directory.
//!
//! An archive is a `.tar.gz` holding a manifest, then a consistent copy of the
//! database. The master key is left out unless asked for: whoever holds both
//! can read everything.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use ring::digest::{Context as Hasher, SHA256};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use tv_server::{BACKUPS, DATABASE, MASTER_KEY};

const MANIFEST: &str = "manifest.json";
const FORMAT: u32 = 1;
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    format: u32,
    /// Version of TokenVeil that wrote the archive.
    version: String,
    created_unix: u64,
    /// Recognise the keys in use without revealing them. More than one while a
    /// key rotation is running.
    key_fingerprints: Vec<String>,
    /// SHA-256 of each file, in hexadecimal.
    files: BTreeMap<String, String>,
}

/// Where the key was found, to tell the administrator what else to save.
pub struct Summary {
    pub path: Option<PathBuf>,
    pub key_fingerprints: Vec<String>,
    pub key_included: bool,
}

pub enum Destination {
    /// Next to the database, in `backups/`.
    Default,
    File(PathBuf),
    StandardOutput,
}

pub fn create(
    data_dir: &Path,
    key_file: &Path,
    destination: Destination,
    include_key: bool,
) -> Result<Summary> {
    let key_fingerprints = fingerprints(key_file)?;
    let work = tempfile::tempdir_in(data_dir)
        .with_context(|| format!("cannot write in {}", data_dir.display()))?;
    let copy = work.path().join(DATABASE);
    copy_database(&data_dir.join(DATABASE), &copy)?;

    let mut entries = vec![(DATABASE, copy)];
    if include_key {
        entries.push((MASTER_KEY, key_file.to_owned()));
    }
    let mut files = BTreeMap::new();
    for (name, path) in &entries {
        files.insert((*name).to_owned(), file_digest(path)?);
    }
    let created_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("the system clock is set before 1970")?
        .as_secs();
    let manifest = Manifest {
        format: FORMAT,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        created_unix,
        key_fingerprints,
        files,
    };

    let backups = data_dir.join(BACKUPS);
    fs::create_dir_all(&backups).with_context(|| format!("cannot create {}", backups.display()))?;
    let path = match destination {
        Destination::StandardOutput => {
            write_archive(io::stdout().lock(), &manifest, &entries)?;
            None
        }
        Destination::File(path) => Some(path),
        Destination::Default => Some(backups.join(format!("tokenveil-{created_unix}.tar.gz"))),
    };
    if let Some(path) = &path {
        let file = create_private(path)?;
        write_archive(&file, &manifest, &entries)?;
        file.sync_all()?;
    }
    // The server reminds the administrator when no file here is recent, and
    // the archive may have gone elsewhere.
    fs::write(backups.join("last-backup"), [])?;
    Ok(Summary {
        path,
        key_fingerprints: manifest.key_fingerprints,
        key_included: include_key,
    })
}

/// Writes one compact file from a single read transaction: correct while the
/// server is writing, and without slowing it down.
pub fn copy_database(from: &Path, to: &Path) -> Result<()> {
    let source = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("cannot open the database {}", from.display()))?;
    source.busy_timeout(Duration::from_secs(30))?;
    let target = to.to_str().context("the path is not valid UTF-8")?;
    create_private(to)?;
    source
        .execute("VACUUM INTO ?1", [target])
        .context("copy of the database failed")?;
    check_database(to)
}

pub fn check_database(path: &Path) -> Result<()> {
    let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let verdict: String = database.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if verdict != "ok" {
        bail!("the database {} is damaged", path.display());
    }
    Ok(())
}

/// Replaces the content of `data_dir`. The caller guarantees that no server
/// uses it. Besides archives, accepts the plain database files that the server
/// saves before an upgrade: the key is then checked at the next start.
pub fn restore(data_dir: &Path, key_file: &Path, source: impl Read, replace: bool) -> Result<()> {
    let target = data_dir.join(DATABASE);
    if target.exists() && !replace {
        bail!(
            "{} already holds an instance: add --replace to overwrite it \
             (its database is kept in {BACKUPS}/)",
            data_dir.display()
        );
    }
    let work = tempfile::tempdir_in(data_dir)
        .with_context(|| format!("cannot write in {}", data_dir.display()))?;
    let restored = work.path().join(DATABASE);
    let mut source = BufReader::new(source);
    let key = if source.fill_buf()?.starts_with(SQLITE_MAGIC) {
        io::copy(&mut source, &mut create_private(&restored)?)?;
        None
    } else {
        unpack(source, work.path(), key_file)?
    };
    check_database(&restored)?;

    let journals = ["-wal", "-shm"].map(|suffix| format!("{DATABASE}{suffix}"));
    if target.exists() {
        // Plain copies: the present database may be too damaged to be read.
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let kept = data_dir.join(BACKUPS).join(format!("replaced-{now}"));
        fs::create_dir_all(&kept)?;
        for name in journals.iter().map(String::as_str).chain([DATABASE]) {
            let file = data_dir.join(name);
            if file.exists() {
                fs::copy(&file, kept.join(name))?;
            }
        }
    }
    if let Some(key) = key {
        move_private(&key, key_file)?;
    }
    // A journal left by the previous database would corrupt the new one.
    for name in &journals {
        remove_if_present(&data_dir.join(name))?;
    }
    fs::rename(&restored, &target)?;
    File::open(data_dir)?.sync_all()?;
    Ok(())
}

fn write_archive(
    writer: impl Write,
    manifest: &Manifest,
    entries: &[(&str, PathBuf)],
) -> Result<()> {
    let mut archive = tar::Builder::new(GzEncoder::new(writer, Compression::default()));
    let text = serde_json::to_vec_pretty(manifest)?;
    append(&mut archive, MANIFEST, text.len() as u64, manifest, &*text)?;
    for (name, path) in entries {
        let file = File::open(path)?;
        append(&mut archive, name, file.metadata()?.len(), manifest, file)?;
    }
    archive.into_inner()?.finish()?.flush()?;
    Ok(())
}

fn append(
    archive: &mut tar::Builder<impl Write>,
    name: &str,
    size: u64,
    manifest: &Manifest,
    content: impl Read,
) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(size);
    header.set_mode(0o600);
    header.set_mtime(manifest.created_unix);
    archive.append_data(&mut header, name, content)?;
    Ok(())
}

/// Extracts the archive in `directory` and checks that a key opens it. Returns
/// the key of the archive when it has to be installed.
fn unpack(archive: impl Read, directory: &Path, key_file: &Path) -> Result<Option<PathBuf>> {
    let manifest = extract(archive, directory)?;
    if !manifest.files.contains_key(DATABASE) {
        bail!("this archive holds no database");
    }
    let key_in_archive = directory.join(MASTER_KEY);
    let install_key = !key_file.exists();
    let available = match (install_key, manifest.files.contains_key(MASTER_KEY)) {
        (false, _) => fingerprints(key_file)?,
        (true, true) => fingerprints(&key_in_archive)?,
        (true, false) => bail!(
            "this backup was made without its master key: first put the key with \
             fingerprint {} in {}",
            manifest.key_fingerprints.join(", "),
            key_file.display()
        ),
    };
    if !manifest
        .key_fingerprints
        .iter()
        .all(|key| available.contains(key))
    {
        bail!(
            "the master key {} (fingerprint {}) does not open this backup, \
             which needs the key with fingerprint {}",
            key_file.display(),
            available.join(", "),
            manifest.key_fingerprints.join(", ")
        );
    }

    Ok(install_key.then_some(key_in_archive))
}

/// Extracts the known files only, and checks each against the manifest.
fn extract(archive: impl Read, directory: &Path) -> Result<Manifest> {
    const NOT_A_BACKUP: &str = "this is not a TokenVeil backup, or it is incomplete";
    let mut archive = tar::Archive::new(GzDecoder::new(archive));
    let mut found = BTreeMap::new();
    for entry in archive.entries().context(NOT_A_BACKUP)? {
        let mut entry = entry.context(NOT_A_BACKUP)?;
        let path = entry.path().context(NOT_A_BACKUP)?.into_owned();
        let Some(name) = [MANIFEST, DATABASE, MASTER_KEY]
            .into_iter()
            .find(|name| path == Path::new(name))
        else {
            bail!(NOT_A_BACKUP);
        };
        let target = directory.join(name);
        io::copy(&mut entry, &mut create_private(&target)?).context(NOT_A_BACKUP)?;
        found.insert(name.to_owned(), file_digest(&target)?);
    }
    if found.remove(MANIFEST).is_none() {
        bail!(NOT_A_BACKUP);
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(directory.join(MANIFEST))?)
        .ok()
        .context(NOT_A_BACKUP)?;
    if manifest.format != FORMAT {
        bail!(
            "this backup was written by TokenVeil {}, which is newer than this version",
            manifest.version
        );
    }
    if manifest.files != found {
        bail!("this backup is damaged: the checksums do not match");
    }
    Ok(manifest)
}

/// Short identifiers of the keys in a key file, safe to print.
fn fingerprints(key_file: &Path) -> Result<Vec<String>> {
    let text = fs::read_to_string(key_file)
        .with_context(|| format!("cannot read the master key {}", key_file.display()))?;
    let keys: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut hasher = Hasher::new(&SHA256);
            hasher.update(b"tokenveil key fingerprint\0");
            hasher.update(line.as_bytes());
            hex(&hasher.finish().as_ref()[..8])
        })
        .collect();
    if keys.is_empty() {
        bail!("the master key file {} is empty", key_file.display());
    }
    Ok(keys)
}

fn file_digest(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Hasher::new(&SHA256);
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hex(hasher.finish().as_ref())),
            read => hasher.update(&buffer[..read]),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Refuses to overwrite: a backup never destroys another one.
fn create_private(path: &Path) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))
}

/// The key may live on another file system, where a rename is impossible.
fn move_private(from: &Path, to: &Path) -> Result<()> {
    let mut file = create_private(to)?;
    file.write_all(&fs::read(from)?)?;
    file.sync_all()?;
    Ok(())
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("cannot remove {}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "fictitious-master-key";

    /// A data directory with one saved note, and its key.
    fn instance(note: &str) -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join(MASTER_KEY), KEY).unwrap();
        let database = Connection::open(directory.path().join(DATABASE)).unwrap();
        database.pragma_update(None, "journal_mode", "wal").unwrap();
        database
            .execute_batch("CREATE TABLE note (text TEXT NOT NULL)")
            .unwrap();
        database
            .execute("INSERT INTO note VALUES (?1)", [note])
            .unwrap();
        directory
    }

    fn notes(data_dir: &Path) -> Vec<String> {
        let database = Connection::open(data_dir.join(DATABASE)).unwrap();
        let mut query = database
            .prepare("SELECT text FROM note ORDER BY rowid")
            .unwrap();
        let rows = query.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    fn save(data_dir: &Path, include_key: bool) -> PathBuf {
        let key = data_dir.join(MASTER_KEY);
        let summary = create(data_dir, &key, Destination::Default, include_key).unwrap();
        summary.path.unwrap()
    }

    fn put_back(data_dir: &Path, archive: &Path, replace: bool) -> Result<()> {
        let key = data_dir.join(MASTER_KEY);
        restore(data_dir, &key, File::open(archive).unwrap(), replace)
    }

    #[test]
    fn empty_instance_gets_everything_back() {
        let source = instance("first");
        let archive = save(source.path(), true);
        let empty = tempfile::tempdir().unwrap();
        put_back(empty.path(), &archive, false).unwrap();
        assert_eq!(notes(empty.path()), ["first"]);
        assert_eq!(
            fs::read_to_string(empty.path().join(MASTER_KEY)).unwrap(),
            KEY
        );
    }

    #[test]
    fn backup_is_consistent_while_the_server_writes() {
        let source = instance("first");
        let writer = Connection::open(source.path().join(DATABASE)).unwrap();
        writer
            .execute("INSERT INTO note VALUES ('in the journal')", [])
            .unwrap();
        writer
            .execute_batch("BEGIN; INSERT INTO note VALUES ('not committed')")
            .unwrap();
        let archive = save(source.path(), true);
        let empty = tempfile::tempdir().unwrap();
        put_back(empty.path(), &archive, false).unwrap();
        assert_eq!(notes(empty.path()), ["first", "in the journal"]);
    }

    #[test]
    fn missing_or_wrong_key_is_reported_with_the_expected_fingerprint() {
        let archive_dir = instance("first");
        let archive = save(archive_dir.path(), false);
        let empty = tempfile::tempdir().unwrap();
        let expected = &fingerprints(&archive_dir.path().join(MASTER_KEY)).unwrap()[0];

        let error = put_back(empty.path(), &archive, false).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");

        fs::write(empty.path().join(MASTER_KEY), "another key").unwrap();
        let error = put_back(empty.path(), &archive, false).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        assert!(!empty.path().join(DATABASE).exists());
    }

    #[test]
    fn key_rotated_since_the_backup_still_opens_it() {
        let source = instance("first");
        let archive = save(source.path(), false);
        let empty = tempfile::tempdir().unwrap();
        fs::write(empty.path().join(MASTER_KEY), format!("new key\n{KEY}\n")).unwrap();
        put_back(empty.path(), &archive, false).unwrap();
        assert_eq!(notes(empty.path()), ["first"]);
    }

    #[test]
    fn existing_instance_is_replaced_only_on_request() {
        let archive_dir = instance("old");
        let archive = save(archive_dir.path(), false);
        let live = instance("recent");
        assert!(put_back(live.path(), &archive, false).is_err());
        assert_eq!(notes(live.path()), ["recent"]);
        put_back(live.path(), &archive, true).unwrap();
        assert_eq!(notes(live.path()), ["old"]);
        let kept = fs::read_dir(live.path().join(BACKUPS))
            .unwrap()
            .next()
            .unwrap();
        assert_eq!(notes(&kept.unwrap().path()), ["recent"]);
    }

    #[test]
    fn damaged_instance_can_be_replaced() {
        let archive_dir = instance("old");
        let archive = save(archive_dir.path(), false);
        let live = instance("recent");
        fs::write(live.path().join(DATABASE), "not a database").unwrap();
        put_back(live.path(), &archive, true).unwrap();
        assert_eq!(notes(live.path()), ["old"]);
    }

    #[test]
    fn database_saved_before_an_upgrade_is_accepted() {
        let source = instance("old");
        let saved = source.path().join("saved.db");
        copy_database(&source.path().join(DATABASE), &saved).unwrap();
        let live = instance("recent");
        put_back(live.path(), &saved, true).unwrap();
        assert_eq!(notes(live.path()), ["old"]);
    }

    #[test]
    fn damaged_archive_changes_nothing() {
        let source = instance("first");
        let archive = save(source.path(), true);
        let whole = fs::read(&archive).unwrap();
        for cut in [0, 10, whole.len() / 2, whole.len() - 20] {
            let empty = tempfile::tempdir().unwrap();
            let key = empty.path().join(MASTER_KEY);
            assert!(restore(empty.path(), &key, &whole[..cut], false).is_err());
            assert_eq!(
                fs::read_dir(empty.path()).unwrap().count(),
                0,
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn archive_is_private_and_holds_the_key_only_on_request() {
        use std::os::unix::fs::PermissionsExt;
        let source = instance("first");
        let archive = save(source.path(), false);
        assert_eq!(
            fs::metadata(&archive).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let mut content = Vec::new();
        GzDecoder::new(File::open(&archive).unwrap())
            .read_to_end(&mut content)
            .unwrap();
        assert!(!content
            .windows(KEY.len())
            .any(|part| part == KEY.as_bytes()));
    }
}
