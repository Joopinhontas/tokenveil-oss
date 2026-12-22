//! Results already computed for a chunk of text.
//!
//! Clients send the whole conversation again with every message, so nearly all
//! chunks of a request were analysed a moment before. Entries live in memory
//! only, and hold positions, never text. Their keys are digests made with a
//! secret drawn when the process starts: an entry cannot be linked to a text
//! without it.

use std::collections::HashMap;
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use super::pool::lock;
use super::Reading;

type Fingerprint = [u8; 32];

/// Secret and scope of a family of entries.
pub(crate) struct Key(Sha256);

impl Key {
    /// Entries of two scopes are never shared, even for the same text.
    pub(crate) fn new(secret: &[u8; 32], scope: &[&str]) -> Self {
        let mut digest = Sha256::new_with_prefix(secret);
        for part in scope {
            digest.update((part.len() as u64).to_le_bytes());
            digest.update(part);
        }
        Self(digest)
    }

    /// The family of the same scope for another reader.
    pub(crate) fn other(&self) -> Self {
        Self(self.0.clone().chain_update("again"))
    }

    pub(crate) fn of(&self, text: &str) -> Fingerprint {
        self.0.clone().chain_update(text).finalize().into()
    }
}

pub(crate) fn random_secret() -> Result<[u8; 32], getrandom::Error> {
    let mut secret = [0; 32];
    getrandom::fill(&mut secret)?;
    Ok(secret)
}

/// Two generations of entries: when the young one is full it becomes the old
/// one, and entries not read since are forgotten.
pub(crate) struct Cache {
    generations: Mutex<[HashMap<Fingerprint, Reading>; 2]>,
    capacity: usize,
}

impl Cache {
    /// Keeps at most `entries` chunks, about 100 bytes each.
    pub(crate) fn new(entries: usize) -> Self {
        Self {
            generations: Mutex::default(),
            capacity: entries.div_ceil(2),
        }
    }

    pub(crate) fn get(&self, key: &Fingerprint) -> Option<Reading> {
        let mut generations = lock(&self.generations);
        if let Some(hits) = generations[0].get(key) {
            return Some(hits.clone());
        }
        let hits = generations[1].remove(key)?;
        self.store(&mut generations, *key, hits.clone());
        Some(hits)
    }

    pub(crate) fn insert(&self, key: Fingerprint, hits: Reading) {
        self.store(&mut lock(&self.generations), key, hits);
    }

    fn store(
        &self,
        generations: &mut [HashMap<Fingerprint, Reading>; 2],
        key: Fingerprint,
        hits: Reading,
    ) {
        if generations[0].len() >= self.capacity {
            generations.swap(0, 1);
            generations[0].clear();
        }
        generations[0].insert(key, hits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_depend_on_secret_scope_and_text() {
        let key = |secret: u8, scope: &[&str], text: &str| Key::new(&[secret; 32], scope).of(text);
        let reference = key(1, &["acme", "v1"], "text");
        assert_eq!(reference, key(1, &["acme", "v1"], "text"));
        assert_ne!(reference, key(2, &["acme", "v1"], "text"));
        assert_ne!(reference, key(1, &["other", "v1"], "text"));
        assert_ne!(reference, key(1, &["acmev", "1"], "text"));
        assert_ne!(reference, key(1, &["acme", "v1"], "texts"));
        assert_ne!(random_secret().unwrap(), random_secret().unwrap());
    }

    #[test]
    fn size_is_bounded_and_used_entries_stay() {
        let cache = Cache::new(10);
        let key = Key::new(&[0; 32], &[]);
        for i in 0..100 {
            cache.insert(key.of(&i.to_string()), Reading::default());
            assert!(cache.get(&key.of("0")).is_some());
        }
        let kept = (0..100).filter(|i| cache.get(&key.of(&i.to_string())).is_some());
        assert!(kept.count() <= 10);
        assert!(cache.get(&key.of("1")).is_none());
    }
}
