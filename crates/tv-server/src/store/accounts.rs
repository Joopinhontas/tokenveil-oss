//! Users and their web sessions.

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction};
use serde::{Deserialize, Serialize};

use super::projects::Allowed;
use super::{now, Closed, ProjectRefusal, Result, Store};
use crate::crypto::{random_token, token_digest};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Admin,
}

/// Where the identity of a user is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Local,
    Ldap,
    Oidc,
}

macro_rules! text_column {
    ($type:ty { $($variant:ident = $text:literal),+ }) => {
        impl ToSql for $type {
            fn to_sql(&self, column: Assign<'_>) -> rusqlite::Result<()> {
                let text = match self { $(Self::$variant => $text),+ };
                text.to_sql(column)
            }
        }
        impl FromSql for $type {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(FromSqlError::InvalidType),
                }
            }
        }
    };
}
pub(super) use text_column;
text_column!(Role {
    User = "user",
    Admin = "admin"
});
text_column!(Source {
    Local = "local",
    Ldap = "ldap",
    Oidc = "oidc"
});

#[derive(Debug, Clone)]
pub struct User {
    pub username: String,
    pub source: Source,
    pub role: Role,
    /// Directory or SSO groups seen at the last login.
    pub groups: Vec<String>,
    pub tenant: Option<String>,
    pub created_at: f64,
    pub last_login_at: Option<f64>,
    /// Last time that a directory or an SSO provider vouched for them.
    pub confirmed_at: Option<f64>,
    pub closed: Option<Closed>,
    pub new_identifier: Option<NewIdentifier>,
}

/// The directory gives another identifier to the name of an account: the
/// name of somebody else now, or the same person in a directory made again.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NewIdentifier {
    pub id: String,
    /// The account was closed already when this was seen.
    pub closed_before: bool,
}

/// How a web session was opened.
#[derive(Debug, Clone, Default)]
pub struct Opening {
    pub lifetime: f64,
    /// By the SSO provider.
    pub sso: bool,
    /// Digest of the name that the provider gives to its own session.
    pub sso_session: Option<String>,
}

const USER_COLUMNS: &str = "u.username, u.source, u.role, u.groups, u.tenant, u.created_at,
     u.last_login_at, u.confirmed_at, u.closed, u.directory_new_id, u.directory_new_late";

fn read_user(row: &Row<'_>) -> rusqlite::Result<User> {
    let groups: String = row.get(3)?;
    Ok(User {
        username: row.get(0)?,
        source: row.get(1)?,
        role: row.get(2)?,
        groups: serde_json::from_str(&groups).unwrap_or_default(),
        tenant: row.get(4)?,
        created_at: row.get(5)?,
        last_login_at: row.get(6)?,
        confirmed_at: row.get(7)?,
        closed: row.get(8)?,
        new_identifier: row
            .get::<_, Option<String>>(9)?
            .map(|id| {
                let closed_before = row.get(10)?;
                Ok::<_, rusqlite::Error>(NewIdentifier { id, closed_before })
            })
            .transpose()?,
    })
}

/// Identity confirmed by a directory or an SSO provider.
#[derive(Debug)]
pub struct ExternalLogin<'a> {
    pub username: &'a str,
    pub source: Source,
    /// `None` keeps the role given by an administrator.
    pub role: Option<Role>,
    pub groups: &'a [String],
    pub tenant: Option<&'a str>,
    /// What the directory gives to this person alone, if it does.
    pub directory_id: Option<&'a str>,
}

/// Identity confirmed by an SSO provider. Only `issuer` and `subject` tell who
/// it is: names and addresses can be changed or given to someone else.
#[derive(Debug)]
pub struct OidcLogin {
    pub issuer: String,
    pub subject: String,
    /// Name for a new account.
    pub username: String,
    /// `None` keeps the role given by an administrator.
    pub role: Option<Role>,
    pub groups: Vec<String>,
    /// Creates the account when there is none.
    pub create: bool,
    /// Signed-in user who receives this identity.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OidcRefusal {
    /// Another account has the name. Its owner can link the two.
    NameTaken,
    /// No account, and they are not created automatically.
    Unknown,
    /// The identity already opens another account.
    LinkedElsewhere,
}

impl Store {
    /// Finds, links or creates the account of an SSO identity. A linked local
    /// account keeps its role: it can be the way back in.
    pub fn record_oidc_login(
        &self,
        login: &OidcLogin,
    ) -> Result<std::result::Result<User, OidcRefusal>> {
        let groups = serde_json::to_string(&login.groups)?;
        self.write(|db| {
            let identity = (&login.issuer, &login.subject);
            let known: Option<String> = db
                .query_row(
                    "SELECT username FROM users WHERE oidc_issuer = ?1 AND oidc_subject = ?2",
                    identity,
                    |r| r.get(0),
                )
                .optional()?;
            let username = match (known, &login.link) {
                (Some(known), Some(link)) if !known.eq_ignore_ascii_case(link) => {
                    return Ok(Err(OidcRefusal::LinkedElsewhere));
                }
                (Some(known), _) => known,
                (None, Some(link)) => {
                    db.execute(
                        "UPDATE users SET oidc_issuer = ?2, oidc_subject = ?3 WHERE username = ?1",
                        (link, &login.issuer, &login.subject),
                    )?;
                    link.clone()
                }
                (None, None) if !login.create => return Ok(Err(OidcRefusal::Unknown)),
                (None, None) => {
                    let created = db.execute(
                        "INSERT INTO users
                             (username, source, oidc_issuer, oidc_subject, created_at)
                         VALUES (?1, 'oidc', ?2, ?3, ?4) ON CONFLICT DO NOTHING",
                        (&login.username, &login.issuer, &login.subject, now()),
                    )?;
                    if created == 0 {
                        return Ok(Err(OidcRefusal::NameTaken));
                    }
                    login.username.clone()
                }
            };
            db.execute(
                // Only the provider's own accounts: what a directory closed
                // stays closed until the directory says otherwise.
                "UPDATE users SET groups = ?2, last_login_at = ?3,
                     closed = iif(source = 'oidc', NULL, closed),
                     confirmed_at = iif(source = 'oidc', ?3, confirmed_at),
                     role = CASE source WHEN 'oidc' THEN coalesce(?4, role) ELSE role END
                 WHERE username = ?1",
                (&username, &groups, now(), login.role),
            )?;
            Ok(find_user(db, &username)?.ok_or(OidcRefusal::Unknown))
        })
    }

    pub fn user(&self, username: &str) -> Result<Option<User>> {
        self.read(|db| find_user(db, username))
    }

    pub fn users(&self) -> Result<Vec<User>> {
        self.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT {USER_COLUMNS} FROM users u ORDER BY u.username"
            ))?;
            let users = query.query_map([], read_user)?;
            Ok(users.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn has_admin(&self) -> Result<bool> {
        self.read(has_admin)
    }

    /// Hash of a local account, `None` when it has no password.
    pub fn password_hash(&self, username: &str) -> Result<Option<String>> {
        self.read(|db| {
            Ok(db
                .query_row(
                    "SELECT password_hash FROM users WHERE username = ?1 AND source = 'local'",
                    [username],
                    |r| r.get(0),
                )
                .optional()?
                .flatten())
        })
    }

    /// Returns false when the name is taken.
    pub fn create_local_user(&self, username: &str, hash: &str, role: Role) -> Result<bool> {
        self.write(|db| insert_local_user(db, username, hash, role))
    }

    /// Creates the first administrator, unless there is one already. The check
    /// and the creation are one transaction: two claims cannot both succeed.
    pub fn create_first_admin(&self, username: &str, hash: &str) -> Result<bool> {
        self.write(|db| {
            if has_admin(db)? {
                return Ok(false);
            }
            insert_local_user(db, username, hash, Role::Admin)
        })
    }

    /// Replaces the stored hash of the same password by a stronger one.
    pub fn upgrade_password_hash(&self, username: &str, old: &str, new: &str) -> Result<()> {
        self.write(|db| {
            db.execute(
                "UPDATE users SET password_hash = ?3 WHERE username = ?1 AND password_hash = ?2",
                (username, old, new),
            )?;
            Ok(())
        })
    }

    /// Sets a new password and signs the user out everywhere. Returns false
    /// when there is no such local account.
    pub fn set_password(&self, username: &str, hash: &str) -> Result<bool> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE users SET password_hash = ?2 WHERE username = ?1 AND source = 'local'",
                (username, hash),
            )?;
            db.execute("DELETE FROM web_sessions WHERE username = ?1", [username])?;
            self.rights_changed(db);
            Ok(changed == 1)
        })
    }

    /// Returns false when there is no such user.
    pub fn set_role(&self, username: &str, role: Role) -> Result<bool> {
        self.write(|db| {
            let changed = db.execute(
                "UPDATE users SET role = ?2 WHERE username = ?1",
                (username, role),
            )?;
            Ok(changed == 1)
        })
    }

    /// Deletes the user with everything they own. Refused while others use one
    /// of their projects: it must be given to somebody else first. The
    /// conversations that they shared go to the owner of the project.
    pub fn delete_user(&self, username: &str) -> Result<Allowed<()>> {
        self.change(|db| {
            let shared = self.shared_by(db, username)?;
            if shared > 0 {
                return Ok(Err(ProjectRefusal::OwnsShared(shared)));
            }
            self.detach_projects_of(db, username)?;
            self.give_shared_conversations(db, username)?;
            self.terms_changed(db);
            // Nothing links them to the account: the next one with this name
            // would read them.
            db.execute(
                "DELETE FROM custom_terms WHERE scope_username = ?1",
                [username],
            )?;
            // Neither does anything link the mappings that the gateway and the
            // editor keep: only their name says whose they are. A name may hold
            // a `/`, so what follows the start must be the last part.
            for surface in ["gateway", "extension"] {
                db.execute(
                    "DELETE FROM gateway_sessions
                     WHERE substr(id, 1, length(?1)) = ?1
                       AND instr(substr(id, length(?1) + 1), '/') = 0",
                    [tv_core::sessions_of(surface, username)],
                )?;
            }
            db.execute("DELETE FROM users WHERE username = ?1", [username])?;
            self.rights_changed(db);
            Ok(Ok(()))
        })
    }

    /// Creates or refreshes the account behind an external identity. Returns
    /// `None` when the name belongs to an account of another source, or to
    /// another person of the directory: a directory entry must never open
    /// somebody else's account.
    pub fn record_external_login(&self, login: &ExternalLogin<'_>) -> Result<Option<User>> {
        let groups = serde_json::to_string(login.groups)?;
        self.write(|db| {
            let written = db.execute(
                "INSERT INTO users
                     (username, source, role, groups, tenant, created_at, last_login_at,
                      confirmed_at, directory_id)
                 VALUES (?1, ?2, coalesce(?3, 'user'), ?4, ?5, ?6, ?6, ?6, ?7)
                 ON CONFLICT (username) DO UPDATE SET
                     role = coalesce(?3, role), groups = ?4, tenant = ?5, last_login_at = ?6,
                     confirmed_at = ?6, closed = NULL, directory_id = coalesce(?7, directory_id),
                     directory_new_id = iif(?7 IS NULL, directory_new_id, NULL)
                 WHERE source = ?2
                     AND (directory_id IS NULL OR ?7 IS NULL OR directory_id = ?7)",
                (
                    login.username,
                    login.source,
                    login.role,
                    groups,
                    login.tenant,
                    now(),
                    login.directory_id,
                ),
            )?;
            if written == 0 {
                if let Some(id) = login.directory_id {
                    super::standing::note_new_identifier(db, login.username, id)?;
                }
                return Ok(None);
            }
            Ok(find_user(db, login.username)?.filter(|user| user.source == login.source))
        })
    }

    /// Opens a web session and returns its token. Only its digest is stored.
    pub fn open_web_session(&self, username: &str, opening: &Opening) -> Result<String> {
        let token = random_token()?;
        let now = now();
        self.write(|db| {
            db.execute(
                "INSERT INTO web_sessions
                     (token_hash, username, created_at, expires_at, sso, sso_session)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (
                    token_digest(&token),
                    username,
                    now,
                    now + opening.lifetime,
                    opening.sso,
                    &opening.sso_session,
                ),
            )?;
            db.execute(
                "UPDATE users SET last_login_at = ?2 WHERE username = ?1",
                (username, now),
            )?;
            Ok(())
        })?;
        Ok(token)
    }

    /// User behind a session token. Role and groups are read again at every
    /// request, so that a change applies at once. `None` when nobody vouches
    /// for them any more.
    pub fn web_session_user(&self, token: &str) -> Result<Option<User>> {
        let found: Option<(User, Option<f64>)> = self.read(|db| {
            Ok(db
                .prepare_cached(&format!(
                    "SELECT {USER_COLUMNS}, iif(s.sso, s.created_at, NULL) FROM web_sessions s
                     JOIN users u ON u.username = s.username
                     WHERE s.token_hash = ?1 AND s.expires_at > ?2"
                ))?
                .query_row((token_digest(token), now()), |r| {
                    Ok((read_user(r)?, r.get(11)?))
                })
                .optional()?)
        })?;
        let trust = self.trust();
        let found = found.filter(|(user, sso)| trust.holds_session(user, *sso));
        Ok(found.map(|(user, _)| user))
    }

    pub fn close_web_session(&self, token: &str) -> Result<()> {
        self.write(|db| {
            let closed = db.execute(
                "DELETE FROM web_sessions WHERE token_hash = ?1",
                [token_digest(token)],
            )?;
            // Signing out needs no account: a cookie that opens nothing must
            // not make every open stream read its rights again.
            if closed > 0 {
                self.rights_changed(db);
            }
            Ok(())
        })
    }
}

pub(super) fn find_user(db: &Connection, username: &str) -> Result<Option<User>> {
    Ok(db
        .query_row(
            &format!("SELECT {USER_COLUMNS} FROM users u WHERE u.username = ?1"),
            [username],
            read_user,
        )
        .optional()?)
}

fn has_admin(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare("SELECT 1 FROM users WHERE role = 'admin'")?
        .exists([])?)
}

fn insert_local_user(db: &Transaction<'_>, username: &str, hash: &str, role: Role) -> Result<bool> {
    let added = db.execute(
        "INSERT INTO users (username, source, role, password_hash, created_at)
         VALUES (?1, 'local', ?2, ?3, ?4) ON CONFLICT (username) DO NOTHING",
        (username, role, hash, now()),
    )?;
    Ok(added == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), None).unwrap();
        (dir, store)
    }

    fn lasting(lifetime: f64) -> Opening {
        Opening {
            lifetime,
            ..Opening::default()
        }
    }

    #[test]
    fn names_ignore_case() {
        let (_dir, store) = store();
        assert!(store.create_local_user("Alice", "h", Role::User).unwrap());
        assert!(!store.create_local_user("alice", "h", Role::User).unwrap());
        assert_eq!(store.user("ALICE").unwrap().unwrap().username, "Alice");
    }

    #[test]
    fn external_identity_never_opens_a_local_account() {
        let (_dir, store) = store();
        store.create_local_user("root", "h", Role::Admin).unwrap();
        let login = |username, role| ExternalLogin {
            username,
            source: Source::Ldap,
            role,
            groups: &[],
            tenant: None,
            directory_id: None,
        };
        assert!(store
            .record_external_login(&login("ROOT", None))
            .unwrap()
            .is_none());
        store.record_external_login(&login("bruno", None)).unwrap();
        store.set_role("bruno", Role::Admin).unwrap();
        let bruno = store.record_external_login(&login("bruno", None)).unwrap();
        assert_eq!(bruno.unwrap().role, Role::Admin, "given role is kept");
        let bruno = store
            .record_external_login(&login("bruno", Some(Role::User)))
            .unwrap();
        assert_eq!(bruno.unwrap().role, Role::User, "mapped role wins");
    }

    #[test]
    fn sessions_end_with_expiry_password_change_and_deletion() {
        let (_dir, store) = store();
        store.create_local_user("a", "h", Role::User).unwrap();
        let expired = store.open_web_session("a", &lasting(-1.0)).unwrap();
        assert!(store.web_session_user(&expired).unwrap().is_none());
        let token = store.open_web_session("a", &lasting(60.0)).unwrap();
        assert!(store.web_session_user(&token).unwrap().is_some());
        store.set_password("a", "h2").unwrap();
        assert!(store.web_session_user(&token).unwrap().is_none());
        let token = store.open_web_session("a", &lasting(60.0)).unwrap();
        store.delete_user("A").unwrap().unwrap();
        assert!(store.web_session_user(&token).unwrap().is_none());
    }

    /// The mappings of the gateway and of the editor have no owner column:
    /// without this, the next account with the same name restores the tokens
    /// of the conversations of the first one.
    #[test]
    fn the_mappings_of_the_gateway_and_of_the_editor_go_with_the_account() {
        use tv_core::{sessions_of, SessionStore as _};

        let (_dir, store) = store();
        for name in ["Carol", "carol/team", "caroline"] {
            store.create_local_user(name, "h", Role::User).unwrap();
        }
        let id = |surface: &str, user: &str| format!("{}0f0f", sessions_of(surface, user));
        let hers = [id("gateway", "Carol"), id("extension", "Carol")];
        let of_others = [
            id("gateway", "carol/team"),
            id("extension", "carol/team"),
            id("gateway", "caroline"),
            id("extension", "caroline"),
        ];
        for id in hers.iter().chain(&of_others) {
            store.change_session(id, |_| Ok(())).unwrap();
        }
        store.delete_user("CAROL").unwrap().unwrap();
        for id in &hers {
            assert!(store.snapshot(id).unwrap().is_none(), "{id} is left");
        }
        for id in &of_others {
            assert!(store.snapshot(id).unwrap().is_some(), "{id} is gone");
        }
    }

    #[test]
    fn only_a_session_that_ends_asks_for_a_check_of_the_rights() {
        let (_dir, store) = store();
        store.create_local_user("a", "h", Role::User).unwrap();
        let token = store.open_web_session("a", &lasting(60.0)).unwrap();
        let rights = store.rights();
        store.close_web_session("of nobody").unwrap();
        assert!(!rights.has_changed().unwrap(), "anybody can send this");
        store.close_web_session(&token).unwrap();
        assert!(rights.has_changed().unwrap());
    }
}
