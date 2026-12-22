//! Interfaces implemented by the server and consumed by the gateway, so that
//! neither crate depends on the other.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::{EntityType, Session, SessionError};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("session storage unavailable: {0}")]
    Unavailable(String),
}

/// Persists reversible sessions. Implementations that write to disk must
/// encrypt them.
///
/// The trait is synchronous because storage is (SQLite, files). Async callers
/// wrap each call in `spawn_blocking`.
pub trait SessionStore: Send + Sync {
    /// Runs `change` on the session with exclusive access, creating the
    /// session if needed, and saves the result.
    ///
    /// Contract for implementations:
    /// - **Atomic.** Load, change and save form one unit against every other
    ///   `update` on the same id, in this process and in others. Coding
    ///   agents send parallel requests on one session: a separate load and
    ///   save would hand out the same token for two values.
    /// - **Durable before returning.** When `update` returns `Ok`, the new
    ///   session survives a crash. Callers send nothing to a provider before
    ///   that: a token that left without its saved value can never be
    ///   restored, and would be issued again for another value.
    /// - **All or nothing.** When `change` fails, or the save fails, the
    ///   stored session is unchanged. A crash leaves the old or the new
    ///   session, never a mix.
    /// - `change` may run more than once (optimistic stores retry on
    ///   conflict). Only its last run counts.
    ///
    /// Contract for callers: `change` must be quick. Run detection first with
    /// [`crate::Detected::detect`], then call [`Session::anonymize`] in
    /// `change`. Never call an engine or the network inside.
    fn update(
        &self,
        id: &str,
        change: &mut dyn FnMut(&mut Session) -> Result<(), SessionError>,
    ) -> Result<(), StoreError>;

    /// A copy of the session as last saved, to restore a reply without
    /// holding any lock while it streams.
    fn snapshot(&self, id: &str) -> Result<Option<Session>, StoreError>;
}

/// Start of the identifier of every session that `surface` (the gateway, the
/// editor) keeps for `user`. A session has no other link to its owner: a store
/// with accounts deletes by this start when the account goes, so that the next
/// account with the same name finds nothing. Names compare like the accounts
/// do, without the case of ASCII letters. What follows must not hold a `/`.
pub fn sessions_of(surface: &str, user: &str) -> String {
    format!("{surface}/{}/", user.to_ascii_lowercase())
}

/// [`SessionStore::update`] with a return value.
pub trait SessionStoreExt: SessionStore {
    /// Runs `change` like [`SessionStore::update`] and returns what its last
    /// run produced.
    fn update_with<T>(
        &self,
        id: &str,
        mut change: impl FnMut(&mut Session) -> Result<T, SessionError>,
    ) -> Result<T, StoreError> {
        let mut result = None;
        self.update(id, &mut |session| {
            result = Some(change(session)?);
            Ok(())
        })?;
        result.ok_or_else(|| StoreError::Unavailable("update did not run".to_owned()))
    }
}

impl<S: SessionStore + ?Sized> SessionStoreExt for S {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Sent,
    /// Nothing left the network. The reason never contains user content.
    Blocked {
        reason: String,
    },
}

/// One outgoing request, described without any real value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub unix_ms: u64,
    pub user: String,
    pub client: String,
    pub provider: String,
    pub model: String,
    pub session_id: String,
    pub counts: BTreeMap<EntityType, usize>,
    pub outcome: Outcome,
}

pub trait ActivityLog: Send + Sync {
    fn record(&self, activity: Activity) -> Result<(), StoreError>;
}

/// Maps a TokenVeil API key to a user name.
pub trait KeyVerifier: Send + Sync {
    fn verify(&self, key: &str) -> Result<Option<String>, StoreError>;
}

/// Volatile store for the local single-user gateway and for tests.
///
/// Bounded: beyond [`MemoryStore::MAX_SESSIONS`] sessions or
/// [`MemoryStore::MAX_BYTES`] of values, the sessions used least recently
/// are dropped. A dropped session only costs the tokens of an old
/// conversation that a client may still hold.
#[derive(Default)]
pub struct MemoryStore(Mutex<Sessions>);

#[derive(Default)]
struct Sessions {
    by_id: HashMap<String, (u64, Session)>,
    clock: u64,
}

impl MemoryStore {
    pub const MAX_SESSIONS: usize = 256;
    pub const MAX_BYTES: usize = 256 * 1024 * 1024;
}

impl Sessions {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    fn evict(&mut self, keep: &str) {
        loop {
            let bytes: usize = self.by_id.values().map(|(_, s)| s.value_bytes()).sum();
            if self.by_id.len() <= MemoryStore::MAX_SESSIONS && bytes <= MemoryStore::MAX_BYTES {
                return;
            }
            let oldest = self
                .by_id
                .iter()
                .filter(|(id, _)| id.as_str() != keep)
                .min_by_key(|(_, (used, _))| *used)
                .map(|(id, _)| id.clone());
            match oldest {
                Some(id) => self.by_id.remove(&id),
                None => return,
            };
        }
    }
}

impl SessionStore for MemoryStore {
    fn update(
        &self,
        id: &str,
        change: &mut dyn FnMut(&mut Session) -> Result<(), SessionError>,
    ) -> Result<(), StoreError> {
        // Sessions are replaced whole, so a panic elsewhere cannot leave one
        // half written: a poisoned lock is safe to reuse.
        let mut sessions = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut draft = match sessions.by_id.get(id) {
            Some((_, session)) => session.clone(),
            None => Session::new(),
        };
        change(&mut draft)?;
        let used = sessions.tick();
        sessions.by_id.insert(id.to_owned(), (used, draft));
        sessions.evict(id);
        Ok(())
    }

    fn snapshot(&self, id: &str) -> Result<Option<Session>, StoreError> {
        let mut sessions = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let used = sessions.tick();
        Ok(sessions.by_id.get_mut(id).map(|(last, session)| {
            *last = used;
            session.clone()
        }))
    }
}
