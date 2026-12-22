//! What the gateway needs: sessions, activity and keys.

use rusqlite::{Connection, OptionalExtension};
use tv_core::{
    Activity, ActivityLog, KeyVerifier, Session, SessionError, SessionStore, StoreError,
};

use super::{now, place, Result, Store};

const MAPPING: &str = "gateway_sessions.mapping_sealed";

impl Store {
    pub(super) fn open_session(&self, place: &str, sealed: &[u8]) -> Result<Session> {
        Ok(serde_json::from_slice(&self.keys.open(place, sealed)?)?)
    }

    pub(super) fn seal_session(&self, place: &str, session: &Session) -> Result<Vec<u8>> {
        let clear = zeroize::Zeroizing::new(serde_json::to_vec(session)?);
        Ok(self.keys.seal(place, &clear)?)
    }

    /// Changes one session and saves it, as one transaction.
    pub fn change_session<T>(
        &self,
        id: &str,
        change: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<T> {
        self.write(|db| {
            let mut session = self.read_session(db, id)?.unwrap_or_default();
            let result = change(&mut session)?;
            db.execute(
                "INSERT OR REPLACE INTO gateway_sessions VALUES (?1, ?2, ?3)",
                (id, self.seal_session(&place(MAPPING, id), &session)?, now()),
            )?;
            Ok(result)
        })
    }

    fn read_session(&self, db: &Connection, id: &str) -> Result<Option<Session>> {
        let sealed: Option<Vec<u8>> = db
            .query_row(
                "SELECT mapping_sealed FROM gateway_sessions WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        sealed
            .map(|sealed| self.open_session(&place(MAPPING, id), &sealed))
            .transpose()
    }
}

impl SessionStore for Store {
    fn update(
        &self,
        id: &str,
        change: &mut dyn FnMut(&mut Session) -> std::result::Result<(), SessionError>,
    ) -> std::result::Result<(), StoreError> {
        Ok(self.change_session(id, |session| Ok(change(session)?))?)
    }

    fn snapshot(&self, id: &str) -> std::result::Result<Option<Session>, StoreError> {
        Ok(self.read(|db| self.read_session(db, id))?)
    }
}

impl ActivityLog for Store {
    fn record(&self, activity: Activity) -> std::result::Result<(), StoreError> {
        Ok(self.record_activity(&activity)?)
    }
}

impl KeyVerifier for Store {
    fn verify(&self, key: &str) -> std::result::Result<Option<String>, StoreError> {
        Ok(self.api_key_owner(key)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_change_is_not_saved_and_parallel_changes_all_count() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        let failure = store.update("s", &mut |_| Err(SessionError::InvalidSpan));
        assert!(matches!(failure, Err(StoreError::Session(_))));
        assert!(store.snapshot("s").unwrap().is_none());

        struct Whole;
        impl tv_core::Engine for Whole {
            fn version(&self) -> &str {
                "whole"
            }
            fn detect(
                &self,
                text: &str,
                _: &tv_core::DetectOptions,
            ) -> std::result::Result<Vec<tv_core::Span>, tv_core::EngineError> {
                Ok(vec![tv_core::Span {
                    start: 0,
                    end: text.len(),
                    entity: tv_core::EntityType::new("PERSON")?,
                    score: 1.0,
                }])
            }
        }
        std::thread::scope(|scope| {
            for i in 0..8 {
                let store = &store;
                scope.spawn(move || {
                    store
                        .update("s", &mut |session| {
                            session.anonymize_text(
                                &Whole,
                                &format!("name {i}"),
                                &Default::default(),
                            )?;
                            Ok(())
                        })
                        .unwrap();
                });
            }
        });
        assert_eq!(store.snapshot("s").unwrap().unwrap().len(), 8);
    }
}
