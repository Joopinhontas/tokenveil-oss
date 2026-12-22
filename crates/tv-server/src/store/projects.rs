//! Projects and who may use them. Every operation names the user, and the
//! right is read in the same transaction as the data.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::{now, place, Result, Store};

const NAME: &str = "projects.name_sealed";
const DESCRIPTION: &str = "projects.description_sealed";
pub(super) const INSTRUCTIONS: &str = "projects.instructions_sealed";
pub(super) const RULES: &str = "projects";
/// More than anybody can manage by hand, and a bound for the lists.
pub(super) const MAX_PROJECTS: i64 = 1_000;

/// What a user may do in a project, from the least to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Right {
    /// Read everything and chat.
    Use,
    /// Change the instructions and the knowledge too.
    Edit,
    /// Share and delete too. Never given by sharing.
    #[serde(skip_deserializing)]
    Owner,
}

impl Right {
    /// Stored form of a right that can be given.
    pub(super) fn given(self) -> &'static str {
        match self {
            Self::Use => "use",
            Self::Edit | Self::Owner => "edit",
        }
    }
}

impl FromSql for Right {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "use" => Ok(Self::Use),
            "edit" => Ok(Self::Edit),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

/// Why a project operation did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectRefusal {
    /// The project does not exist, or not for this user. Never tell which.
    Unknown,
    /// The user sees the project but may not do this.
    ReadOnly,
    /// No room left.
    Full,
    /// A member without an account.
    UnknownUser,
    /// The administrator turned sharing off.
    SharingOff,
    /// The owner must give the project to somebody else first.
    OwnerStays,
    /// Open to everyone: leaving would change nothing.
    OpenToAll,
    /// The account owns this many projects that others use.
    OwnsShared(i64),
    /// A conversation that several people share or have shared stays where
    /// they could read it.
    ChatShared,
    /// Nobody else may open the project of this conversation.
    NothingToShare,
}

/// A result that depends on the rights of the user.
pub type Allowed<T> = std::result::Result<T, ProjectRefusal>;

/// Set by the administrator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRules {
    /// Off: a project is only open to its owner, whatever was shared.
    pub sharing: bool,
    /// Knowledge up to this size is sent whole, beyond it is searched.
    pub knowledge_tokens: usize,
}

impl Default for ProjectRules {
    fn default() -> Self {
        Self {
            sharing: true,
            knowledge_tokens: 50_000,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub owner: String,
    pub role: Right,
    pub shared: bool,
    pub starred: bool,
    pub archived: bool,
    pub items: i64,
    /// Estimated size of the whole knowledge.
    pub tokens: i64,
    pub created_at: f64,
    pub updated_at: f64,
}

/// `None` leaves a field as it is.
#[derive(Debug, Default)]
pub struct ProjectChange {
    pub name: Option<String>,
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub archived: Option<bool>,
    /// For this user only.
    pub starred: Option<bool>,
}

impl ProjectChange {
    /// Whether a reader of the project may make this change.
    fn is_personal(&self) -> bool {
        self.name.is_none()
            && self.description.is_none()
            && self.instructions.is_none()
            && self.archived.is_none()
    }
}

const COLUMNS: &str = "p.id, p.username, p.archived, p.created_at, p.updated_at,
    p.username = ?1, m.role, p.everyone,
    EXISTS (SELECT 1 FROM project_stars s WHERE s.project_id = p.id AND s.username = ?1),
    (SELECT count(*) FROM project_items i WHERE i.project_id = p.id),
    (SELECT coalesce(sum(i.tokens), 0) FROM project_items i WHERE i.project_id = p.id),
    p.everyone IS NOT NULL
        OR EXISTS (SELECT 1 FROM project_members o WHERE o.project_id = p.id),
    p.name_sealed, p.description_sealed";
const TABLES: &str =
    "projects p LEFT JOIN project_members m ON m.project_id = p.id AND m.username = ?1";

fn right_of(owns: bool, member: Option<Right>, everyone: Option<Right>, on: bool) -> Option<Right> {
    if owns {
        Some(Right::Owner)
    } else {
        member.max(everyone).filter(|_| on)
    }
}

/// Leaves the transaction function with the refusal, if any.
macro_rules! allowed {
    ($refusal:expr) => {
        if let Err(refusal) = $refusal? {
            return Ok(Err(refusal));
        }
    };
}
pub(super) use allowed;

/// Any change that can give other bytes to the next message.
pub(super) fn touch(db: &Transaction<'_>, id: i64, content: bool) -> Result<()> {
    db.execute(
        "UPDATE projects SET updated_at = ?2, revision = revision + ?3 WHERE id = ?1",
        (id, now(), content),
    )?;
    if content {
        super::tools::distrust_project(db, id)?;
    }
    Ok(())
}

impl Store {
    /// A change that may be refused. A refusal undoes whatever was written
    /// before it: the caller is told that nothing happened, and that is true.
    pub(super) fn change<T>(
        &self,
        change: impl FnOnce(&Transaction<'_>) -> Result<Allowed<T>>,
    ) -> Result<Allowed<T>> {
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = change(&transaction)?;
        match result {
            Ok(_) => transaction.commit()?,
            Err(_) => transaction.rollback()?,
        }
        Ok(result)
    }

    /// What `username` may do in a project, `None` when it must not exist for
    /// them. Reads the rules of the administrator itself: nobody can bring
    /// older ones into a transaction.
    pub(super) fn right(&self, db: &Connection, username: &str, id: i64) -> Result<Option<Right>> {
        let rules = self.rules(db)?;
        let row: Option<(bool, Option<Right>, Option<Right>)> = db
            .prepare_cached(&format!(
                "SELECT p.username = ?1, m.role, p.everyone FROM {TABLES} WHERE p.id = ?2"
            ))?
            .query_row((username, id), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        Ok(
            row.and_then(|(owns, member, everyone)| {
                right_of(owns, member, everyone, rules.sharing)
            }),
        )
    }

    pub(super) fn require(
        &self,
        db: &Connection,
        username: &str,
        id: i64,
        needed: Right,
    ) -> Result<Allowed<()>> {
        Ok(match self.right(db, username, id)? {
            None => Err(ProjectRefusal::Unknown),
            Some(right) if right < needed => Err(ProjectRefusal::ReadOnly),
            Some(_) => Ok(()),
        })
    }

    pub(super) fn rules(&self, db: &Connection) -> Result<ProjectRules> {
        Ok(self.setting_in(db, RULES)?.unwrap_or_default())
    }

    pub fn project_rules(&self) -> Result<ProjectRules> {
        self.read(|db| self.rules(db))
    }

    /// Own projects and those shared with the user, the most recent first.
    pub fn projects(&self, username: &str) -> Result<Vec<Project>> {
        self.read(|db| {
            let rules = self.rules(db)?;
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS} FROM {TABLES}
                 WHERE p.username = ?1 OR m.role IS NOT NULL OR p.everyone IS NOT NULL
                 ORDER BY p.updated_at DESC, p.id DESC"
            ))?;
            let mut rows = query.query([username])?;
            let mut projects = Vec::new();
            while let Some(row) = rows.next()? {
                projects.extend(self.open_project(row, rules)?);
            }
            Ok(projects)
        })
    }

    /// A project with its instructions.
    pub fn project(&self, username: &str, id: i64) -> Result<Option<(Project, String)>> {
        self.read(|db| {
            let rules = self.rules(db)?;
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS}, p.instructions_sealed FROM {TABLES} WHERE p.id = ?2"
            ))?;
            let mut rows = query.query((username, id))?;
            let Some(row) = rows.next()? else {
                return Ok(None);
            };
            let Some(project) = self.open_project(row, rules)? else {
                return Ok(None);
            };
            let sealed: Vec<u8> = row.get(14)?;
            let instructions = self.keys.open_text(&place(INSTRUCTIONS, id), &sealed)?;
            Ok(Some((project, instructions)))
        })
    }

    /// `None` when the user may not see it. Nothing is decrypted then.
    fn open_project(&self, row: &Row<'_>, rules: ProjectRules) -> Result<Option<Project>> {
        let Some(role) = right_of(row.get(5)?, row.get(6)?, row.get(7)?, rules.sharing) else {
            return Ok(None);
        };
        let id: i64 = row.get(0)?;
        let text = |column, sealed: Vec<u8>| self.keys.open_text(&place(column, id), &sealed);
        Ok(Some(Project {
            id,
            name: text(NAME, row.get(12)?)?,
            description: text(DESCRIPTION, row.get(13)?)?,
            owner: row.get(1)?,
            role,
            shared: row.get::<_, bool>(11)? && rules.sharing,
            starred: row.get(8)?,
            archived: row.get(2)?,
            items: row.get(9)?,
            tokens: row.get(10)?,
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
        }))
    }

    pub fn create_project(
        &self,
        username: &str,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<Allowed<i64>> {
        self.change(|db| {
            let owned: i64 = db.query_row(
                "SELECT count(*) FROM projects WHERE username = ?1",
                [username],
                |r| r.get(0),
            )?;
            if owned >= MAX_PROJECTS {
                return Ok(Err(ProjectRefusal::Full));
            }
            // The texts are sealed for the identifier, known after the insertion.
            db.execute(
                "INSERT INTO projects (username, name_sealed, description_sealed,
                     instructions_sealed, created_at, updated_at)
                 VALUES (?1, x'', x'', x'', ?2, ?2)",
                (username, now()),
            )?;
            let id = db.last_insert_rowid();
            self.write_texts(db, id, Some(name), Some(description), Some(instructions))?;
            Ok(Ok(id))
        })
    }

    fn write_texts(
        &self,
        db: &Transaction<'_>,
        id: i64,
        name: Option<&str>,
        description: Option<&str>,
        instructions: Option<&str>,
    ) -> Result<()> {
        let seal = |column, text: Option<&str>| {
            text.map(|text| self.keys.seal(&place(column, id), text.as_bytes()))
                .transpose()
        };
        db.execute(
            "UPDATE projects SET name_sealed = coalesce(?2, name_sealed),
                 description_sealed = coalesce(?3, description_sealed),
                 instructions_sealed = coalesce(?4, instructions_sealed)
             WHERE id = ?1",
            (
                id,
                seal(NAME, name)?,
                seal(DESCRIPTION, description)?,
                seal(INSTRUCTIONS, instructions)?,
            ),
        )?;
        Ok(())
    }

    pub fn change_project(
        &self,
        username: &str,
        id: i64,
        change: &ProjectChange,
    ) -> Result<Allowed<()>> {
        let needed = if change.is_personal() {
            Right::Use
        } else {
            Right::Edit
        };
        self.change(|db| {
            allowed!(self.require(db, username, id, needed));
            match change.starred {
                Some(true) => db.execute(
                    "INSERT OR IGNORE INTO project_stars VALUES (?1, ?2)",
                    (id, username),
                )?,
                Some(false) => db.execute(
                    "DELETE FROM project_stars WHERE project_id = ?1 AND username = ?2",
                    (id, username),
                )?,
                None => 0,
            };
            if change.is_personal() {
                return Ok(Ok(()));
            }
            self.write_texts(
                db,
                id,
                change.name.as_deref(),
                change.description.as_deref(),
                change.instructions.as_deref(),
            )?;
            db.execute(
                "UPDATE projects SET archived = coalesce(?2, archived) WHERE id = ?1",
                (id, change.archived),
            )?;
            if change.instructions.is_some() {
                self.prune_project(db, id)?;
            }
            touch(db, id, change.instructions.is_some())?;
            Ok(Ok(()))
        })
    }

    /// The conversations stay with their authors, without what they knew of
    /// the project. See [`Self::detach`] for the shared ones.
    pub fn delete_project(&self, username: &str, id: i64) -> Result<Allowed<()>> {
        let done = self.change(|db| {
            allowed!(self.require(db, username, id, Right::Owner));
            self.detach(db, id)?;
            db.execute("DELETE FROM projects WHERE id = ?1", [id])?;
            self.rights_changed(db);
            Ok(Ok(()))
        })?;
        if done.is_ok() {
            self.forget_deleted()?;
        }
        Ok(done)
    }

    /// Before the projects of a user disappear with their account.
    pub(super) fn detach_projects_of(&self, db: &Transaction<'_>, username: &str) -> Result<()> {
        let mut query = db.prepare("SELECT id FROM projects WHERE username = ?1")?;
        let ids: Vec<i64> = query
            .query_map([username], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.into_iter().try_for_each(|id| self.detach(db, id))
    }

    /// Empties the journal, where deleted rows stay until it is written over.
    /// Put off when another program reads the database.
    pub(super) fn forget_deleted(&self) -> Result<()> {
        self.read(|db| Ok(db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tv_core::Session;

    use super::super::{rotate_master_key, DbError, NewItem, DATABASE};
    use super::*;
    use crate::store::{Basis, ConversationChange, Marks, Role, Sharing};

    fn open(data: &Path) -> Store {
        Store::open(data, None).unwrap()
    }

    /// Alice with a project of one item. Returns both identifiers.
    fn filled(store: &Store) -> (i64, i64) {
        store.create_local_user("alice", "x", Role::User).unwrap();
        let project = store.create_project("alice", "name", "about", "orders");
        let project = project.unwrap().unwrap();
        let item = NewItem {
            kind: "text",
            name: "item".into(),
            content: "content".into(),
            size: 7,
        };
        let item = store.add_item("alice", project, &item).unwrap().unwrap();
        (project, item.id)
    }

    #[test]
    fn a_new_master_key_still_opens_every_text() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        let (project, item) = filled(&store);
        drop(store);
        rotate_master_key(dir.path()).unwrap();
        let store = open(dir.path());
        let (read, instructions) = store.project("alice", project).unwrap().unwrap();
        assert_eq!(
            [read.name, read.description, instructions],
            ["name", "about", "orders"]
        );
        let (item, content) = store.item("alice", project, item).unwrap().unwrap();
        assert_eq!([item.name, content], ["item", "content"]);
    }

    #[test]
    fn what_is_deleted_leaves_no_trace_even_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        let (project, item) = filled(&store);
        let sealed = |sql: &str| -> Vec<u8> {
            store
                .read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?))
                .unwrap()
        };
        let on_disk = |bytes: &[u8]| {
            ["", "-wal"].iter().any(|suffix| {
                let path = dir.path().join(format!("{DATABASE}{suffix}"));
                let file = std::fs::read(path).unwrap_or_default();
                file.windows(bytes.len()).any(|part| part == bytes)
            })
        };
        let content = sealed("SELECT content_sealed FROM project_items");
        let orders = sealed("SELECT instructions_sealed FROM projects");
        assert!(on_disk(&content) && on_disk(&orders));
        store.delete_item("alice", project, item).unwrap().unwrap();
        assert!(!on_disk(&content) && on_disk(&orders));
        store.delete_project("alice", project).unwrap().unwrap();
        assert!(!on_disk(&orders));
    }

    /// Between the reading of a project and the sending of a message, anything
    /// may change.
    #[test]
    fn a_message_prepared_with_an_old_project_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        let (project, item) = filled(&store);
        store.create_local_user("bob", "x", Role::User).unwrap();
        let shared = |everyone| {
            let sharing = Sharing {
                everyone,
                members: Vec::new(),
            };
            store
                .share_project("alice", project, &sharing)
                .unwrap()
                .unwrap();
        };
        shared(Some(Right::Use));
        let chat = store.create_conversation("bob", "t", true, Some(project), true);
        let chat = chat.unwrap().unwrap();
        let send = |content: Option<&_>| {
            let mask = |_: &mut Session| Ok(("text".to_owned(), ()));
            let basis = Basis {
                project: content,
                shared: false,
                memory: &[],
            };
            store.add_user_message("bob", chat, &basis, "t", (false, Marks::default()), mask)
        };
        let read = || store.project_content("bob", project).unwrap().unwrap();
        let refused = |content: Option<&_>| matches!(send(content), Err(DbError::ProjectChanged));

        let content = read();
        assert!(send(Some(&content)).unwrap().is_some());
        assert!(refused(None), "moved in meanwhile");
        store.delete_item("alice", project, item).unwrap().unwrap();
        assert!(refused(Some(&content)), "changed meanwhile");
        let content = read();
        shared(None);
        assert!(refused(Some(&content)), "closed meanwhile");
        shared(Some(Right::Use));
        assert!(send(Some(&content)).unwrap().is_some());
        let out = ConversationChange {
            project: Some(None),
            ..ConversationChange::default()
        };
        store
            .change_conversation("bob", chat, &out)
            .unwrap()
            .unwrap();
        assert!(refused(Some(&content)), "moved out meanwhile");
        assert_eq!(store.messages("bob", chat).unwrap().unwrap().len(), 2);
    }
}
