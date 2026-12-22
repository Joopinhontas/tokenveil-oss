//! Bounded memory of past work. Agents send the whole conversation again at
//! every turn, so only new content should cost anything.

use std::sync::{Arc, Mutex, PoisonError};

use lru::LruCache;
use ring::digest::{Context, SHA256};

pub type Key = [u8; 32];

/// Hashes fields with their length, so that ("ab", "c") and ("a", "bc") differ.
pub fn key(fields: &[&str]) -> Key {
    let mut context = Context::new(&SHA256);
    for field in fields {
        context.update(&(field.len() as u64).to_le_bytes());
        context.update(field.as_bytes());
    }
    let mut key = [0; 32];
    key.copy_from_slice(context.finish().as_ref());
    key
}

pub struct Cache<V: ?Sized> {
    inner: Mutex<Inner<V>>,
    capacity: usize,
}

struct Inner<V: ?Sized> {
    entries: LruCache<Key, (Arc<V>, usize)>,
    bytes: usize,
}

impl<V: ?Sized> Cache<V> {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                entries: LruCache::unbounded(),
                bytes: 0,
            }),
            capacity,
        }
    }

    pub fn get(&self, key: &Key) -> Option<Arc<V>> {
        // Entries are inserted whole: a poisoned lock is safe to reuse.
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.entries.get(key).map(|(value, _)| Arc::clone(value))
    }

    /// `bytes` is the approximate memory held by `value`.
    pub fn insert(&self, key: Key, value: Arc<V>, bytes: usize) {
        const OVERHEAD: usize = 128;
        let bytes = bytes + OVERHEAD;
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.bytes += bytes;
        if let Some((_, replaced)) = inner.entries.put(key, (value, bytes)) {
            inner.bytes -= replaced;
        }
        while inner.bytes > self.capacity {
            let Some((_, (_, evicted))) = inner.entries.pop_lru() else {
                break;
            };
            inner.bytes -= evicted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_the_least_recently_used_entries() {
        let cache: Cache<str> = Cache::new(1000);
        for name in ["a", "b", "c"] {
            cache.insert(key(&[name]), name.into(), 200);
        }
        assert!(cache.get(&key(&["a"])).is_some());
        cache.insert(key(&["d"]), "d".into(), 200);
        assert!(cache.get(&key(&["a"])).is_some());
        assert!(cache.get(&key(&["b"])).is_none());
        cache.insert(key(&["a"]), "a".into(), 5000);
        assert!(cache.get(&key(&["a"])).is_none());
    }

    #[test]
    fn keys_depend_on_field_boundaries() {
        assert_ne!(key(&["ab", "c"]), key(&["a", "bc"]));
    }
}
