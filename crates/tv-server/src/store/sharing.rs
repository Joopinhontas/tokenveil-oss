//! Who may open a project besides its owner, and what happens to those who may
//! not any more.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::projects::{allowed, touch, Allowed, MAX_PROJECTS, RULES};
use super::{ProjectRefusal, ProjectRules, Result, Right, Store};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub username: String,
    pub role: Right,
}

/// Who may open a project besides its owner.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sharing {
    pub everyone: Option<Right>,
    pub members: Vec<Member>,
}

/// A project as an administrator sees it: never what it is about.
#[derive(Debug, Clone, Serialize)]
pub struct Ownership {
    pub id: i64,
    pub owner: String,
    pub shared: bool,
    pub members: i64,
    pub items: i64,
    pub created_at: f64,
    pub updated_at: f64,
}

/// Shared with at least one person, allowed or not by the administrator.
const SHARED: &str = "(p.everyone IS NOT NULL
    OR EXISTS (SELECT 1 FROM project_members o WHERE o.project_id = p.id))";

/// Name of an account as stored, and whether it owns the project.
fn account(db: &Connection, username: &str, project: i64) -> Result<Option<(String, bool)>> {
    Ok(db
        .query_row(
            "SELECT u.username, u.username = p.username FROM users u, projects p
             WHERE u.username = ?1 AND p.id = ?2",
            (username, project),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

fn add_member(db: &Transaction<'_>, project: i64, username: &str, role: Right) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO project_members VALUES (?1, ?2, ?3)",
        (project, username, role.given()),
    )?;
    Ok(())
}

impl Store {
    /// A change after which some people may have lost a project, or any
    /// project when `None`. The values of the project leave the mappings of
    /// their conversations in the same transaction.
    fn closing<T>(
        &self,
        project: Option<i64>,
        change: impl FnOnce(&Transaction<'_>) -> Result<Allowed<T>>,
    ) -> Result<Allowed<T>> {
        let done = self.change(|db| {
            let open = self.open_conversations(db, project)?;
            let done = match change(db)? {
                Ok(done) => done,
                Err(refusal) => return Ok(Err(refusal)),
            };
            let still_open = self.open_conversations(db, project)?;
            for lost in open.difference(&still_open) {
                self.prune_conversation(db, *lost)?;
            }
            self.rights_changed(db);
            Ok(Ok(done))
        })?;
        if done.is_ok() {
            self.forget_deleted()?;
        }
        Ok(done)
    }

    /// Private conversations in a project that their author may use. A shared
    /// one belongs to the project: who loses the project cannot read it any
    /// more, and its mapping stays whole for the others.
    fn open_conversations(&self, db: &Connection, project: Option<i64>) -> Result<BTreeSet<i64>> {
        let mut query = db.prepare(
            "SELECT id, username, project_id FROM conversations
             WHERE project_id IS NOT NULL AND NOT shared AND (?1 IS NULL OR project_id = ?1)",
        )?;
        let mut rows = query.query([project])?;
        let mut open = BTreeSet::new();
        while let Some(row) = rows.next()? {
            let username: String = row.get(1)?;
            if self.right(db, &username, row.get(2)?)?.is_some() {
                open.insert(row.get(0)?);
            }
        }
        Ok(open)
    }

    /// Changes some of the rules and returns them all.
    pub fn change_project_rules(
        &self,
        sharing: Option<bool>,
        knowledge_tokens: Option<usize>,
    ) -> Result<Allowed<ProjectRules>> {
        self.closing(None, |db| {
            let old = self.rules(db)?;
            let rules = ProjectRules {
                sharing: sharing.unwrap_or(old.sharing),
                knowledge_tokens: knowledge_tokens.unwrap_or(old.knowledge_tokens),
            };
            self.save_setting_in(db, RULES, &rules)?;
            Ok(Ok(rules))
        })
    }

    pub fn project_sharing(&self, username: &str, id: i64) -> Result<Allowed<Sharing>> {
        self.read(|db| {
            allowed!(self.require(db, username, id, Right::Use));
            let everyone =
                db.query_row("SELECT everyone FROM projects WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
            let mut query = db.prepare(
                "SELECT username, role FROM project_members WHERE project_id = ?1
                 ORDER BY username",
            )?;
            let members = query
                .query_map([id], |r| {
                    Ok(Member {
                        username: r.get(0)?,
                        role: r.get(1)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Ok(Sharing { everyone, members }))
        })
    }

    /// Replaces the whole list. While sharing is off, it can only be emptied.
    /// Whoever loses the project loses its values at the same time.
    pub fn share_project(&self, username: &str, id: i64, sharing: &Sharing) -> Result<Allowed<()>> {
        let private = sharing.everyone.is_none() && sharing.members.is_empty();
        self.closing(Some(id), |db| {
            allowed!(self.require(db, username, id, Right::Owner));
            if !self.rules(db)?.sharing && !private {
                return Ok(Err(ProjectRefusal::SharingOff));
            }
            db.execute("DELETE FROM project_members WHERE project_id = ?1", [id])?;
            db.execute(
                "UPDATE projects SET everyone = ?2 WHERE id = ?1",
                (id, sharing.everyone.map(Right::given)),
            )?;
            for member in &sharing.members {
                let Some((name, is_owner)) = account(db, &member.username, id)? else {
                    return Ok(Err(ProjectRefusal::UnknownUser));
                };
                // The owner keeps every right.
                if !is_owner {
                    add_member(db, id, &name, member.role)?;
                }
            }
            touch(db, id, false)?;
            Ok(Ok(()))
        })
    }

    /// Takes the user off the list of a project.
    pub fn leave_project(&self, username: &str, id: i64) -> Result<Allowed<()>> {
        self.closing(Some(id), |db| {
            match self.right(db, username, id)? {
                None => return Ok(Err(ProjectRefusal::Unknown)),
                Some(Right::Owner) => return Ok(Err(ProjectRefusal::OwnerStays)),
                Some(_) => {}
            }
            let person = (id, username);
            db.execute(
                "DELETE FROM project_members WHERE project_id = ?1 AND username = ?2",
                person,
            )?;
            if self.right(db, username, id)?.is_some() {
                return Ok(Err(ProjectRefusal::OpenToAll));
            }
            db.execute(
                "DELETE FROM project_stars WHERE project_id = ?1 AND username = ?2",
                person,
            )?;
            touch(db, id, false)?;
            Ok(Ok(()))
        })
    }

    /// Gives a project to another account. `by` is the owner, or `None` for an
    /// administrator. The old owner may still edit. Returns how many terms
    /// that only the old owner declared do not protect the project any more.
    pub fn transfer_project(&self, by: Option<&str>, id: i64, to: &str) -> Result<Allowed<i64>> {
        self.closing(Some(id), |db| {
            if let Some(owner) = by {
                allowed!(self.require(db, owner, id, Right::Owner));
                // Giving is sharing with one person.
                if !self.rules(db)?.sharing {
                    return Ok(Err(ProjectRefusal::SharingOff));
                }
            }
            let owner: Option<String> = db
                .query_row("SELECT username FROM projects WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            let Some(owner) = owner else {
                return Ok(Err(ProjectRefusal::Unknown));
            };
            let to = match account(db, to, id)? {
                None => return Ok(Err(ProjectRefusal::UnknownUser)),
                Some((_, true)) => return Ok(Ok(0)),
                Some((name, false)) => name,
            };
            let count = |sql: &str, username: &str| -> Result<i64> {
                Ok(db.query_row(sql, [username], |r| r.get(0))?)
            };
            let owned = count("SELECT count(*) FROM projects WHERE username = ?1", &to)?;
            if owned >= MAX_PROJECTS {
                return Ok(Err(ProjectRefusal::Full));
            }
            let person = (id, &to);
            db.execute("UPDATE projects SET username = ?2 WHERE id = ?1", person)?;
            db.execute(
                "DELETE FROM project_members WHERE project_id = ?1 AND username = ?2",
                person,
            )?;
            add_member(db, id, &owner, Right::Edit)?;
            // Other terms now apply: what was prepared with the old ones must
            // not be sent.
            touch(db, id, true)?;
            let terms = "SELECT count(*) FROM custom_terms WHERE scope_username = ?1";
            Ok(Ok(count(terms, &owner)?))
        })
    }

    /// Every project, for the administrators.
    pub fn ownerships(&self) -> Result<Vec<Ownership>> {
        self.read(|db| {
            let mut query = db.prepare(&format!(
                "SELECT p.id, p.username, {SHARED},
                     (SELECT count(*) FROM project_members m WHERE m.project_id = p.id),
                     (SELECT count(*) FROM project_items i WHERE i.project_id = p.id),
                     p.created_at, p.updated_at
                 FROM projects p ORDER BY p.username, p.id"
            ))?;
            let rows = query.query_map([], |r| {
                Ok(Ownership {
                    id: r.get(0)?,
                    owner: r.get(1)?,
                    shared: r.get(2)?,
                    members: r.get(3)?,
                    items: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Projects that others would lose with this account.
    pub(super) fn shared_by(&self, db: &Connection, username: &str) -> Result<i64> {
        let sql = format!("SELECT count(*) FROM projects p WHERE p.username = ?1 AND {SHARED}");
        Ok(db.query_row(&sql, [username], |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tv_core::{DetectOptions, Detected, EntityType, Session, Span};

    use super::*;
    use crate::store::{Basis, Marks, Role};

    const VALUE: &str = "Max Morel";

    /// Alice with an empty project, Bob and Carol.
    fn ready(data: &Path) -> (Store, i64) {
        let store = Store::open(data, None).unwrap();
        for name in ["alice", "bob", "carol"] {
            store.create_local_user(name, "x", Role::User).unwrap();
        }
        let project = store.create_project("alice", "name", "", "").unwrap();
        (store, project.unwrap())
    }

    fn sharing(everyone: Option<Right>, members: &[&str]) -> Sharing {
        let member = |username: &&str| Member {
            username: (*username).into(),
            role: Right::Use,
        };
        Sharing {
            everyone,
            members: members.iter().map(member).collect(),
        }
    }

    /// A conversation that received a value of the project.
    fn chat(store: &Store, username: &str, project: i64) -> i64 {
        let chat = store.create_conversation(username, "t", true, Some(project), true);
        let chat = chat.unwrap().unwrap();
        let content = store.project_content(username, project).unwrap();
        let mask = |session: &mut Session| {
            let span = Span {
                start: 0,
                end: VALUE.len(),
                entity: EntityType::new("PERSON").unwrap(),
                score: 1.0,
            };
            let found = Detected {
                text: VALUE,
                spans: vec![span],
            };
            session.anonymize(&[found], &DetectOptions::default())?;
            Ok(("Hello".to_owned(), ()))
        };
        let basis = Basis {
            project: content.as_ref(),
            shared: false,
            memory: &[],
        };
        let sent =
            store.add_user_message(username, chat, &basis, "t", (false, Marks::default()), mask);
        sent.unwrap().unwrap();
        chat
    }

    fn knows(store: &Store, username: &str, chat: i64) -> bool {
        store.mapping(username, chat).unwrap().len() == 1
    }

    #[test]
    fn who_loses_a_project_loses_its_values_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (store, project) = ready(dir.path());
        let share = |sharing: &Sharing| {
            let done = store.share_project("alice", project, sharing);
            done.unwrap().unwrap();
        };
        share(&sharing(None, &["bob", "carol"]));
        let [alices, bobs, carols] = ["alice", "bob", "carol"].map(|u| chat(&store, u, project));
        assert!(knows(&store, "bob", bobs));

        // Bob is taken off the list.
        share(&sharing(None, &["carol"]));
        assert!(!knows(&store, "bob", bobs));
        assert!(knows(&store, "carol", carols) && knows(&store, "alice", alices));

        // Everyone, then not any more. Carol is still named.
        share(&sharing(Some(Right::Use), &["carol"]));
        let bobs = chat(&store, "bob", project);
        share(&sharing(None, &["carol"]));
        assert!(!knows(&store, "bob", bobs) && knows(&store, "carol", carols));

        // Carol leaves.
        store.leave_project("carol", project).unwrap().unwrap();
        assert!(!knows(&store, "carol", carols));

        // The administrator closes every project to all but its owner.
        share(&sharing(Some(Right::Use), &[]));
        let bobs = chat(&store, "bob", project);
        store
            .change_project_rules(Some(false), None)
            .unwrap()
            .unwrap();
        assert!(!knows(&store, "bob", bobs) && knows(&store, "alice", alices));
    }

    #[test]
    fn a_project_changes_hands_with_its_rights() {
        let dir = tempfile::tempdir().unwrap();
        let (store, project) = ready(dir.path());
        store
            .share_project("alice", project, &sharing(None, &["bob"]))
            .unwrap()
            .unwrap();
        let alices = chat(&store, "alice", project);
        let give = |by, to| store.transfer_project(by, project, to).unwrap();
        assert_eq!(give(Some("bob"), "bob"), Err(ProjectRefusal::ReadOnly));
        assert_eq!(give(Some("carol"), "carol"), Err(ProjectRefusal::Unknown));
        assert_eq!(give(Some("alice"), "x"), Err(ProjectRefusal::UnknownUser));
        assert_eq!(give(Some("alice"), "ALICE"), Ok(0), "already hers");

        let before = store.project_content("bob", project).unwrap().unwrap();
        assert_eq!(give(Some("alice"), "BOB"), Ok(0));
        let after = store.project_content("bob", project).unwrap().unwrap();
        assert_eq!(
            (before.owner.as_str(), after.owner.as_str()),
            ("alice", "bob")
        );
        assert_ne!(before.revision, after.revision, "other terms apply");
        let list = store.project_sharing("bob", project).unwrap().unwrap();
        assert_eq!(list.members.len(), 1);
        assert_eq!(
            (list.members[0].username.as_str(), list.members[0].role),
            ("alice", Right::Edit)
        );
        assert!(knows(&store, "alice", alices));

        // While nothing may be shared, only an administrator can, and the old
        // owner is out.
        store
            .change_project_rules(Some(false), None)
            .unwrap()
            .unwrap();
        let bobs = chat(&store, "bob", project);
        assert_eq!(give(Some("bob"), "carol"), Err(ProjectRefusal::SharingOff));
        assert_eq!(give(None, "carol"), Ok(0));
        assert!(store.project("bob", project).unwrap().is_none());
        assert!(!knows(&store, "bob", bobs));
        assert_eq!(
            store.transfer_project(None, 99, "bob").unwrap(),
            Err(ProjectRefusal::Unknown)
        );
    }

    /// The answer says that nothing changed: it must be true, above all for
    /// "everyone".
    #[test]
    fn a_refused_sharing_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (store, project) = ready(dir.path());
        let member = |username: &str| Member {
            username: username.into(),
            role: Right::Use,
        };
        let only_bob = Sharing {
            everyone: None,
            members: vec![member("bob")],
        };
        let shared = store.share_project("alice", project, &only_bob);
        shared.unwrap().unwrap();
        let wrong = Sharing {
            everyone: Some(Right::Edit),
            members: vec![member("carol"), member("nobody")],
        };
        let refused = store.share_project("alice", project, &wrong).unwrap();
        assert_eq!(refused, Err(ProjectRefusal::UnknownUser));
        let now = store.project_sharing("alice", project).unwrap().unwrap();
        assert_eq!(now.everyone, None);
        let names: Vec<_> = now.members.iter().map(|m| m.username.as_str()).collect();
        assert_eq!(names, ["bob"]);
        assert!(store.project("carol", project).unwrap().is_none());
        assert!(store.project("bob", project).unwrap().is_some());
    }
}
