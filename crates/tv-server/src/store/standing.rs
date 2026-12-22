//! Accounts that somebody else vouches for: how long they stay open without
//! news, and what closes with them.

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{OptionalExtension, ToSql, Transaction};
use serde::{Deserialize, Serialize};

use super::accounts::text_column;
use super::{now, Result, Source, Store, User};
use crate::connectors::oauth::Account;
use crate::settings::{LdapSettings, OidcSettings};

/// Why nobody vouches for an account any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    /// The directory does not know it any more.
    Gone,
    Disabled,
    NotInGroup,
}
text_column!(Closed {
    Gone = "gone",
    Disabled = "disabled",
    NotInGroup = "not_in_group"
});

/// How long an account stays open without news, in seconds.
#[derive(Debug, Clone, Copy)]
pub struct Trust {
    /// Since the directory last confirmed it.
    pub directory: f64,
    /// Since the sign-in with the SSO provider that opened a session.
    pub sso_session: f64,
    /// Since the last sign-in with the SSO provider, for the API keys.
    pub sso_keys: f64,
}

impl Trust {
    /// Whether the keys and the work of a user still count.
    pub fn holds(&self, user: &User) -> bool {
        let allowed = match user.source {
            Source::Local => return true,
            Source::Ldap => self.directory,
            Source::Oidc => self.sso_keys,
        };
        user.closed.is_none() && user.confirmed_at.is_some_and(|at| now() - at < allowed)
    }

    /// The same for a web session, given when SSO opened it, if it did.
    pub fn holds_session(&self, user: &User, sso: Option<f64>) -> bool {
        let recent = sso.is_none_or(|opened| now() - opened < self.sso_session);
        let vouched = match user.source {
            Source::Local | Source::Oidc => user.closed.is_none(),
            Source::Ldap => self.holds(user),
        };
        recent && vouched
    }
}

impl Default for Trust {
    fn default() -> Self {
        Self {
            directory: LdapSettings::default().silence(),
            sso_session: OidcSettings::default().session(),
            sso_keys: OidcSettings::default().keys(),
        }
    }
}

/// A person that the directory still has.
pub struct Seen {
    pub username: String,
    /// What the directory gives to this person alone, if it does.
    pub id: Option<String>,
    pub groups: Vec<String>,
    pub tenant: Option<String>,
}

/// What closes with an account: the accounts of its connectors, to revoke.
#[derive(Default)]
pub struct Left {
    pub username: String,
    pub connectors: Vec<Account>,
}

const CLOSES: &str = "user.closed";
const SAME_PERSON: &str = "user.same_person";

/// Keeps what the directory now says of a name, for the administrator.
pub(super) fn note_new_identifier(db: &Transaction<'_>, username: &str, id: &str) -> Result<()> {
    db.execute(
        "UPDATE users SET directory_new_id = ?2,
             directory_new_late = iif(directory_new_id = ?2, directory_new_late,
                                      closed IS NOT NULL)
         WHERE username = ?1 AND source = 'ldap' AND directory_id <> ?2",
        (username, id),
    )?;
    Ok(())
}

impl Store {
    pub fn trust(&self) -> Trust {
        *self.trust_cell()
    }

    /// Applies to the sessions and keys that exist already.
    pub fn trust_directory(&self, settings: &LdapSettings) {
        self.trust_cell().directory = settings.silence();
    }

    pub fn trust_sso(&self, settings: &OidcSettings) {
        let mut trust = self.trust_cell();
        trust.sso_session = settings.session();
        trust.sso_keys = settings.keys();
    }

    /// Whether the work that a user started may go on.
    pub fn is_open(&self, username: &str) -> Result<bool> {
        let trust = self.trust();
        Ok(self.user(username)?.is_some_and(|user| trust.holds(&user)))
    }

    /// Directory accounts through which something can still be read, with
    /// the identifier that the directory gave to each, if it did.
    pub fn held_by_directory(&self) -> Result<Vec<(String, Option<String>)>> {
        self.read(|db| {
            let mut query = db.prepare(
                "SELECT username, directory_id FROM users u WHERE source = 'ldap' AND closed IS NULL AND (
                     EXISTS (SELECT 1 FROM web_sessions s
                             WHERE s.username = u.username AND s.expires_at > ?1)
                     OR EXISTS (SELECT 1 FROM api_keys k
                                WHERE k.username = u.username AND NOT k.revoked
                                    AND (k.expires_at IS NULL OR k.expires_at > ?1))
                     OR EXISTS (SELECT 1 FROM connector_accounts c
                                WHERE c.username = u.username))
                 ORDER BY username",
            )?;
            let names = query.query_map([now()], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(names.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Every directory account that is open, read by nobody or not, whose
    /// identifier is known and was not seen to change.
    pub fn open_in_directory(&self) -> Result<Vec<(String, Option<String>)>> {
        self.read(|db| {
            let mut query = db.prepare(
                "SELECT username, directory_id FROM users
                 WHERE source = 'ldap' AND closed IS NULL AND directory_id IS NOT NULL
                     AND directory_new_id IS NULL
                 ORDER BY username",
            )?;
            let names = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(names.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn note_new_identifiers(&self, people: &[(String, String)]) -> Result<()> {
        self.write(|db| {
            for (username, id) in people {
                note_new_identifier(db, username, id)?;
            }
            Ok(())
        })
    }

    /// How many accounts wait for an administrator to say who they are.
    pub fn new_identifiers(&self) -> Result<i64> {
        self.read(|db| {
            let sql = "SELECT count(*) FROM users WHERE directory_new_id IS NOT NULL";
            Ok(db.query_row(sql, [], |r| r.get(0))?)
        })
    }

    /// An administrator says that these accounts belong to the same people as
    /// before, each under the identifier that they were shown. The accounts
    /// that closed for that reason open again. All of them or none: false
    /// when the directory said something else since.
    pub fn same_people(&self, admin: &str, people: &[(String, String)]) -> Result<bool> {
        self.write(|db| {
            let waits = "SELECT 1 FROM users WHERE username = ?1 AND directory_new_id = ?2";
            for person in people {
                if !db.prepare_cached(waits)?.exists((&person.0, &person.1))? {
                    return Ok(false);
                }
            }
            for (username, id) in people {
                // What the directory itself closed stays so until it says
                // otherwise, at the next sign-in.
                let username: String = db.query_row(
                    "UPDATE users SET directory_id = ?2, directory_new_id = NULL,
                         closed = iif(closed = 'gone', NULL, closed)
                     WHERE username = ?1 RETURNING username",
                    (username, id),
                    |r| r.get(0),
                )?;
                super::journal::write(db, admin, SAME_PERSON, Some(&username))?;
            }
            self.rights_changed(db);
            Ok(true)
        })
    }

    /// Keeps what the directory said of these people at `asked_at`.
    pub fn confirm(&self, people: &[Seen], asked_at: f64) -> Result<()> {
        self.write(|db| {
            let mut update = db.prepare(
                "UPDATE users SET confirmed_at = ?2, groups = ?3, tenant = ?4,
                     directory_id = coalesce(directory_id, ?6),
                     directory_new_id = iif(?6 IS NULL, directory_new_id, NULL)
                 WHERE username = ?1 AND source = 'ldap' AND closed IS NULL
                     AND (coalesce(confirmed_at, 0) <= ?2 OR confirmed_at > ?5)",
            )?;
            // A date after now was written by a clock that was ahead.
            let now = now();
            for person in people {
                let groups = serde_json::to_string(&person.groups)?;
                let tenant = &person.tenant;
                update.execute((&person.username, asked_at, groups, tenant, now, &person.id))?;
            }
            Ok(())
        })
    }

    /// Closes an account that `source` does not vouch for any more: its
    /// sessions end, its keys are suspended and its connectors forgotten.
    /// Nothing happens when it was confirmed after `asked_at`, unless that
    /// date is in the future: a clock that was ahead wrote it.
    pub fn close_account(
        &self,
        username: &str,
        source: Source,
        why: Closed,
        asked_at: f64,
    ) -> Result<Option<Left>> {
        self.write(|db| {
            let name: Option<String> = db
                .query_row(
                    "UPDATE users SET closed = ?3 WHERE username = ?1 AND source = ?2
                         AND closed IS NULL
                         AND (coalesce(confirmed_at, 0) <= ?4 OR confirmed_at > ?5)
                     RETURNING username",
                    (username, source, why, asked_at, now()),
                    |r| r.get(0),
                )
                .optional()?;
            name.map(|name| self.take_everything(db, name, why))
                .transpose()
        })
    }

    fn take_everything(&self, db: &Transaction<'_>, username: String, why: Closed) -> Result<Left> {
        db.execute("DELETE FROM web_sessions WHERE username = ?1", [&username])?;
        let connectors = self.take_accounts_of(db, &username)?;
        let why = serde_json::to_value(why)?;
        let target = format!("{username} ({})", why.as_str().unwrap_or_default());
        super::journal::write(db, "", CLOSES, Some(&target))?;
        self.rights_changed(db);
        Ok(Left {
            username,
            connectors,
        })
    }

    /// The same for somebody that the SSO provider sent back without the
    /// right to enter. A local account keeps its password: only the sessions
    /// that the provider opened end.
    pub fn close_identity(&self, issuer: &str, subject: &str, why: Closed) -> Result<Option<Left>> {
        let known: Option<(String, Source)> = self.read(|db| {
            let sql =
                "SELECT username, source FROM users WHERE oidc_issuer = ?1 AND oidc_subject = ?2";
            let row = db.query_row(sql, (issuer, subject), |r| Ok((r.get(0)?, r.get(1)?)));
            Ok(row.optional()?)
        })?;
        match known {
            Some((username, Source::Oidc)) => {
                self.close_account(&username, Source::Oidc, why, now())
            }
            Some(_) => {
                self.end_sso_sessions(issuer, Some(subject), None, now())?;
                Ok(None)
            }
            None => Ok(None),
        }
    }

    /// Ends the sessions that an SSO provider opened before `before`: all
    /// those of a person, or the one that it names. Returns how many.
    pub fn end_sso_sessions(
        &self,
        issuer: &str,
        subject: Option<&str>,
        session: Option<&str>,
        before: f64,
    ) -> Result<usize> {
        self.write(|db| {
            let ended = db.execute(
                "DELETE FROM web_sessions WHERE sso AND created_at <= ?4
                     AND (?2 IS NOT NULL OR ?3 IS NOT NULL)
                     AND (?3 IS NULL OR sso_session = ?3
                          OR (?2 IS NOT NULL AND sso_session IS NULL))
                     AND username IN (SELECT username FROM users
                         WHERE oidc_issuer = ?1 AND (?2 IS NULL OR oidc_subject = ?2))",
                (issuer, subject, session, before),
            )?;
            if ended > 0 {
                self.rights_changed(db);
            }
            Ok(ended)
        })
    }

    /// Forgets the connectors of the people that SSO has not seen since
    /// `before`. Nobody tells whether they left.
    pub fn forget_absent(&self, before: f64) -> Result<Vec<Left>> {
        self.write(|db| {
            let names: Vec<String> = db
                .prepare(
                    "SELECT username FROM users u WHERE source = 'oidc'
                         AND coalesce(confirmed_at, 0) < ?1
                         AND EXISTS (SELECT 1 FROM connector_accounts c
                                     WHERE c.username = u.username)",
                )?
                .query_map([before], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let left = names.into_iter().map(|username| {
                Ok(Left {
                    connectors: self.take_accounts_of(db, &username)?,
                    username,
                })
            });
            left.collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ExternalLogin, OidcLogin, Opening};

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        (dir, store)
    }

    fn from_directory(store: &Store, username: &str) -> User {
        let login = ExternalLogin {
            username,
            source: Source::Ldap,
            role: None,
            groups: &[],
            tenant: None,
            directory_id: None,
        };
        store.record_external_login(&login).unwrap().unwrap()
    }

    /// The directory decides for its own accounts: another way in does not
    /// open what it closed.
    #[test]
    fn sso_does_not_reopen_what_the_directory_closed() {
        let (_dir, store) = store();
        from_directory(&store, "carla");
        let (_, key) = store.create_api_key("carla", "cli", "api", None).unwrap();
        let sso = |link: Option<&str>| OidcLogin {
            issuer: "https://sso.example".into(),
            subject: "carla-at-sso".into(),
            username: "carla".into(),
            role: None,
            groups: Vec::new(),
            create: false,
            link: link.map(str::to_owned),
        };
        store
            .record_oidc_login(&sso(Some("carla")))
            .unwrap()
            .unwrap();
        let left = store.close_account("carla", Source::Ldap, Closed::Gone, now());
        assert!(left.unwrap().is_some());

        // The provider still knows her: she signs in there.
        let user = store.record_oidc_login(&sso(None)).unwrap().unwrap();
        assert_eq!(user.closed, Some(Closed::Gone));
        let opening = Opening {
            lifetime: 60.0,
            sso: true,
            sso_session: None,
        };
        let session = store.open_web_session("carla", &opening).unwrap();
        assert!(store.web_session_user(&session).unwrap().is_none());
        assert!(store.api_key_owner(&key).unwrap().is_none());
    }

    /// A clock that was ahead for a moment leaves dates in the future: they
    /// must not protect a leaver until the clock catches up.
    #[test]
    fn a_date_in_the_future_does_not_keep_a_leaver_in() {
        let (dir, store) = store();
        from_directory(&store, "carla");
        let db = rusqlite::Connection::open(dir.path().join(crate::store::DATABASE)).unwrap();
        db.execute("UPDATE users SET confirmed_at = ?1", [now() + 86_400.0])
            .unwrap();
        let left = store.close_account("carla", Source::Ldap, Closed::Gone, now());
        assert!(left.unwrap().is_some());
    }
}
