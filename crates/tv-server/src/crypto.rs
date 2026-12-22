//! Encryption of sensitive columns, and the master key file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use zeroize::Zeroizing;

const FORMAT: u8 = 1;
const KEY_ID_LEN: usize = 4;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 1 + KEY_ID_LEN + NONCE_LEN;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("the system random generator failed")]
    Random,
    #[error("a stored value cannot be decrypted")]
    Unreadable,
    #[error("a stored value was encrypted with a master key that is not available")]
    UnknownKey,
    #[error("cannot read or write the master key file {}: {reason}", .path.display())]
    KeyFile { path: PathBuf, reason: io::Error },
    #[error(
        "the master key file {} must hold 32 random bytes in base64 \
         (create it with: openssl rand -base64 32)", .0.display()
    )]
    KeyFormat(PathBuf),
}

/// Random bytes from the operating system.
pub fn random<const N: usize>() -> Result<[u8; N], CryptoError> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| CryptoError::Random)?;
    Ok(bytes)
}

/// Unguessable identifier of 256 bits, safe in a URL.
pub fn random_token() -> Result<String, CryptoError> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// Digest under which a high-entropy token is stored, in hexadecimal. The
/// Python application used the same one, so its API keys keep working.
pub fn token_digest(token: &str) -> String {
    hex(digest(&SHA256, token.as_bytes()).as_ref())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

struct Key {
    id: [u8; KEY_ID_LEN],
    cipher: XChaCha20Poly1305,
}

impl Key {
    fn new(bytes: &[u8; 32]) -> Self {
        let mut labelled = Zeroizing::new(b"tokenveil key id\0".to_vec());
        labelled.extend_from_slice(bytes);
        let hash = digest(&SHA256, &labelled);
        let mut id = [0; KEY_ID_LEN];
        id.copy_from_slice(&hash.as_ref()[..KEY_ID_LEN]);
        Self {
            id,
            cipher: XChaCha20Poly1305::new(bytes.into()),
        }
    }
}

/// The current master key, followed by older ones kept during a rotation.
pub struct Keyring {
    current: Key,
    older: Vec<Key>,
}

impl Keyring {
    /// Reads the key file. One key per line: the first encrypts, the others
    /// only decrypt what a rotation has not re-encrypted yet.
    pub fn read(path: &Path) -> Result<Self, CryptoError> {
        let text = read_key_file(path)?;
        let mut keys = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| decode_key(line).map(|bytes| Key::new(&bytes)))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| CryptoError::KeyFormat(path.to_owned()))?
            .into_iter();
        let current = keys
            .next()
            .ok_or_else(|| CryptoError::KeyFormat(path.to_owned()))?;
        Ok(Self {
            current,
            older: keys.collect(),
        })
    }

    pub fn has_older_keys(&self) -> bool {
        !self.older.is_empty()
    }

    /// Encrypts `clear`. `place` names the column and row: a value copied to
    /// another place in the database no longer decrypts.
    pub fn seal(&self, place: &str, clear: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let nonce = random::<NONCE_LEN>()?;
        let encrypted = self
            .current
            .cipher
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: clear,
                    aad: place.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Unreadable)?;
        let mut sealed = Vec::with_capacity(HEADER_LEN + encrypted.len());
        sealed.push(FORMAT);
        sealed.extend_from_slice(&self.current.id);
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&encrypted);
        Ok(sealed)
    }

    pub fn open(&self, place: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        if sealed.len() < HEADER_LEN || sealed[0] != FORMAT {
            return Err(CryptoError::Unreadable);
        }
        let (header, encrypted) = sealed.split_at(HEADER_LEN);
        let (id, nonce) = header[1..].split_at(KEY_ID_LEN);
        let key = std::iter::once(&self.current)
            .chain(&self.older)
            .find(|key| key.id == id)
            .ok_or(CryptoError::UnknownKey)?;
        key.cipher
            .decrypt(
                &XNonce::try_from(nonce).map_err(|_| CryptoError::Unreadable)?,
                Payload {
                    msg: encrypted,
                    aad: place.as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| CryptoError::Unreadable)
    }

    pub fn open_text(&self, place: &str, sealed: &[u8]) -> Result<String, CryptoError> {
        String::from_utf8(self.open(place, sealed)?.to_vec()).map_err(|_| CryptoError::Unreadable)
    }

    /// Whether `sealed` already uses the current key.
    pub fn is_current(&self, sealed: &[u8]) -> bool {
        sealed.len() >= HEADER_LEN && sealed[1..=KEY_ID_LEN] == self.current.id
    }
}

fn key_file_error(path: &Path) -> impl FnOnce(io::Error) -> CryptoError + '_ {
    move |reason| CryptoError::KeyFile {
        path: path.to_owned(),
        reason,
    }
}

fn read_key_file(path: &Path) -> Result<Zeroizing<String>, CryptoError> {
    fs::read_to_string(path)
        .map(Zeroizing::new)
        .map_err(key_file_error(path))
}

fn decode_key(line: &str) -> Option<Zeroizing<[u8; 32]>> {
    let bytes = Zeroizing::new(STANDARD.decode(line).ok()?);
    let key: [u8; 32] = bytes.as_slice().try_into().ok()?;
    Some(Zeroizing::new(key))
}

fn new_key_line() -> Result<Zeroizing<String>, CryptoError> {
    let bytes = Zeroizing::new(random::<32>()?);
    Ok(Zeroizing::new(STANDARD.encode(*bytes)))
}

/// Creates the key file with a random key. Fails if the file exists: an
/// existing key is never replaced.
pub fn create_key_file(path: &Path) -> Result<(), CryptoError> {
    write_private(path, &new_key_line()?)
}

/// Puts a new key on top of the key file and keeps the older ones below.
pub fn prepend_new_key(path: &Path) -> Result<(), CryptoError> {
    let older = read_key_file(path)?;
    let content = Zeroizing::new(format!("{}\n{}", *new_key_line()?, older.trim()));
    replace_private(path, &content)
}

/// Removes the older keys, once nothing uses them any more.
pub fn forget_older_keys(path: &Path) -> Result<(), CryptoError> {
    let text = read_key_file(path)?;
    let current = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| CryptoError::KeyFormat(path.to_owned()))?;
    replace_private(path, current)
}

/// Replaces the file in one step, so that a crash never leaves half a key.
fn replace_private(path: &Path, content: &str) -> Result<(), CryptoError> {
    let draft = path.with_extension("new");
    // A draft left by a crash was never in use.
    let _ = fs::remove_file(&draft);
    write_private(&draft, content)?;
    fs::rename(&draft, path).map_err(key_file_error(path))
}

fn write_private(path: &Path, content: &str) -> Result<(), CryptoError> {
    let write = || {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        writeln!(file, "{content}")?;
        file.sync_all()
    };
    write().map_err(key_file_error(path))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn key_file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("master.key");
        create_key_file(&path).unwrap();
        (dir, path)
    }

    #[test]
    fn value_opens_only_in_its_place() {
        let (_dir, path) = key_file();
        let keys = Keyring::read(&path).unwrap();
        let sealed = keys.seal("messages.content:1", b"Lebrun").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"Lebrun"));
        assert_eq!(
            keys.open_text("messages.content:1", &sealed).unwrap(),
            "Lebrun"
        );
        assert!(keys.open("messages.content:2", &sealed).is_err());
    }

    /// Sealed by 2.0.0: an update of the cipher must not lose what servers
    /// already stored.
    #[test]
    fn value_sealed_by_an_earlier_release_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("master.key");
        fs::write(&path, "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=\n").unwrap();
        let keys = Keyring::read(&path).unwrap();
        let sealed: Vec<u8> = (0..SEALED_BY_2_0_0.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&SEALED_BY_2_0_0[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(
            keys.open_text("messages.content:1", &sealed).unwrap(),
            "Lebrun"
        );
        assert!(keys.open("messages.content:2", &sealed).is_err());
    }

    const SEALED_BY_2_0_0: &str = "01a9ede86848b633ae2dbe7392e6b5f8c1d7be0392a7633287c769f7ad056772f5d70ce0645d02ed1f42b078989967130ed7b8";

    #[test]
    fn every_altered_byte_is_detected() {
        let (_dir, path) = key_file();
        let keys = Keyring::read(&path).unwrap();
        let sealed = keys.seal("p", b"value").unwrap();
        for i in 0..sealed.len() {
            let mut altered = sealed.clone();
            altered[i] ^= 1;
            assert!(keys.open("p", &altered).is_err(), "byte {i}");
            assert!(keys.open("p", &sealed[..i]).is_err(), "cut at {i}");
        }
    }

    #[test]
    fn rotation_keeps_old_values_readable_until_the_old_key_is_forgotten() {
        let (_dir, path) = key_file();
        let sealed = Keyring::read(&path).unwrap().seal("p", b"old").unwrap();
        prepend_new_key(&path).unwrap();
        let rotating = Keyring::read(&path).unwrap();
        assert_eq!(rotating.open_text("p", &sealed).unwrap(), "old");
        assert!(!rotating.is_current(&sealed));
        let resealed = rotating.seal("p", b"old").unwrap();
        forget_older_keys(&path).unwrap();
        let after = Keyring::read(&path).unwrap();
        assert!(!after.has_older_keys());
        assert_eq!(after.open_text("p", &resealed).unwrap(), "old");
        assert!(matches!(
            after.open("p", &sealed),
            Err(CryptoError::UnknownKey)
        ));
    }

    #[test]
    fn key_file_is_private_and_never_overwritten() {
        let (_dir, path) = key_file();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(create_key_file(&path).is_err());
    }

    #[test]
    fn malformed_key_is_refused_without_being_printed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k");
        for content in ["", "fictitious", "Zmljdml0aW91cw=="] {
            fs::write(&path, content).unwrap();
            let error = Keyring::read(&path).err().unwrap().to_string();
            assert!(error.contains("openssl rand"), "{error}");
            assert!(content.is_empty() || !error.contains(content));
        }
    }
}
