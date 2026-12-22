//! What a person lets the AI remember. Every operation names the person, and
//! no other name reaches their lines, an administrator's included.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use tv_core::Session;

use super::conversations::Reach;
use super::{now, place, Message, Result, Store};

const LINE: &str = "memory_lines.line_sealed";
const POLICY: &str = "memory";
/// Lines kept in one memory: they go with every message.
pub const MOST_LINES: usize = 50;
/// Lines that may wait for an answer in one memory. Nothing is looked for
/// beyond.
pub const MOST_PROPOSED: usize = 20;

/// What a line says, and what is sensitive in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub text: String,
    /// Sensitive values of the text with their categories, as they were known
    /// in the conversation it comes from. A date of birth that answers a
    /// question is only a date once it is alone: it must stay masked.
    pub known: BTreeMap<String, String>,
}

/// One line of a memory.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: i64,
    pub project_id: Option<i64>,
    /// Where the person said it, as long as it exists.
    pub conversation_id: Option<i64>,
    pub created_at: f64,
    pub updated_at: f64,
    #[serde(skip)]
    pub proposed: bool,
    #[serde(skip)]
    pub said: Said,
}

/// Why a line was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryRefusal {
    /// No such line or project for this person.
    Unknown,
    /// [`MOST_LINES`] is reached.
    Full,
}

/// Everything that one person sees of their own memory.
pub struct Memories {
    pub allowed: bool,
    pub on: bool,
    pub lines: Vec<Line>,
    /// Lines of projects that are not open to them any more. Used nowhere,
    /// and back with the project.
    pub closed: usize,
}

/// A conversation in which something may be worth remembering.
pub struct Past {
    pub project: Option<i64>,
    pub messages: Vec<Message>,
    pub session: Session,
    /// Last message that was already read.
    pub read_to: i64,
    /// When the person turned the memory on.
    pub since: f64,
    /// Kept and proposed lines of the same memory.
    pub lines: Vec<Line>,
}

const COLUMNS: &str = "id, project_id, conversation_id, created_at, updated_at, proposed,
    line_sealed, username";

impl Store {
    /// Whether the administrator lets people use a memory. Off at first.
    pub fn memory_allowed(&self) -> Result<bool> {
        self.read(|db| self.allows_memory(db))
    }

    pub fn allow_memory(&self, allowed: bool) -> Result<()> {
        self.save_setting(POLICY, &allowed)
    }

    fn allows_memory(&self, db: &Connection) -> Result<bool> {
        Ok(self.setting_in(db, POLICY)?.unwrap_or(false))
    }

    /// Since when this person uses their memory, `None` when they do not, or
    /// may not.
    fn memory_since(&self, db: &Connection, username: &str) -> Result<Option<f64>> {
        if !self.allows_memory(db)? {
            return Ok(None);
        }
        chosen(db, username)
    }

    /// Turning it off leaves the lines where they are, unused.
    pub fn turn_memory(&self, username: &str, on: bool) -> Result<()> {
        self.write(|db| {
            let since = on.then(now);
            db.execute(
                "UPDATE users SET memory_since = iif(?2 IS NULL, NULL, coalesce(memory_since, ?2))
                 WHERE username = ?1",
                (username, since),
            )?;
            Ok(())
        })
    }

    /// Every line of a person, in the order they came.
    pub fn memories(&self, username: &str) -> Result<Memories> {
        self.read(|db| {
            let mut memories = Memories {
                allowed: self.allows_memory(db)?,
                on: chosen(db, username)?.is_some(),
                lines: Vec::new(),
                closed: 0,
            };
            let sql = format!("SELECT {COLUMNS} FROM memory_lines WHERE username = ?1 ORDER BY id");
            let mut query = db.prepare_cached(&sql)?;
            let mut rows = query.query([username])?;
            let mut open: BTreeMap<i64, bool> = BTreeMap::new();
            while let Some(row) = rows.next()? {
                let readable = match row.get::<_, Option<i64>>(1)? {
                    None => true,
                    Some(project) => match open.get(&project) {
                        Some(known) => *known,
                        None => {
                            let known = self.right(db, username, project)?.is_some();
                            open.insert(project, known);
                            known
                        }
                    },
                };
                if readable {
                    memories.lines.push(self.open_line(row)?);
                } else {
                    memories.closed += 1;
                }
            }
            Ok(memories)
        })
    }

    fn open_line(&self, row: &Row<'_>) -> Result<Line> {
        let sealed: Vec<u8> = row.get(6)?;
        let said = self
            .keys
            .open(&line_place(&row.get::<_, String>(7)?), &sealed)?;
        Ok(Line {
            id: row.get(0)?,
            project_id: row.get(1)?,
            conversation_id: row.get(2)?,
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
            proposed: row.get(5)?,
            said: serde_json::from_slice(&said)?,
        })
    }

    /// The memory of a person for one project, or for none.
    fn lines_of(&self, db: &Connection, username: &str, project: Option<i64>) -> Result<Vec<Line>> {
        let mut query = db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM memory_lines
             WHERE username = ?1 AND project_id IS ?2 ORDER BY id"
        ))?;
        let mut rows = query.query((username, project))?;
        let mut lines = Vec::new();
        while let Some(row) = rows.next()? {
            lines.push(self.open_line(row)?);
        }
        Ok(lines)
    }

    /// The lines that go with a message of this person in a conversation,
    /// always in the same order. `None` where no memory is used: switched off
    /// by the administrator, by the person or for this conversation, or read
    /// or written by several people.
    pub(super) fn memory_in(
        &self,
        db: &Connection,
        username: &str,
        id: i64,
        reach: &Reach,
    ) -> Result<Option<Vec<Line>>> {
        let without: bool = db
            .prepare_cached("SELECT without_memory FROM conversations WHERE id = ?1")?
            .query_row([id], |r| r.get(0))?;
        let theirs = reach.author.eq_ignore_ascii_case(username);
        if without || reach.joint || !reach.open || !theirs {
            return Ok(None);
        }
        self.memory_for(db, username, reach.project_id)
    }

    fn memory_for(
        &self,
        db: &Connection,
        username: &str,
        project: Option<i64>,
    ) -> Result<Option<Vec<Line>>> {
        if self.memory_since(db, username)?.is_none() {
            return Ok(None);
        }
        if let Some(project) = project {
            if self.right(db, username, project)?.is_none() {
                return Ok(None);
            }
        }
        let mut lines = self.lines_of(db, username, project)?;
        lines.retain(|line| !line.proposed);
        Ok(Some(lines))
    }

    /// The same for a conversation about to be created.
    pub fn memory_to_come(
        &self,
        username: &str,
        project: Option<i64>,
    ) -> Result<Option<Vec<Line>>> {
        self.read(|db| self.memory_for(db, username, project))
    }

    /// The same for a conversation that exists. The second value says whether
    /// it was opened without memory. `None` when the person does not have it.
    pub fn conversation_memory(
        &self,
        username: &str,
        id: i64,
    ) -> Result<Option<(Option<Vec<Line>>, bool)>> {
        self.read(|db| {
            let Some(reach) = self.reach(db, username, id)? else {
                return Ok(None);
            };
            // A choice of its author, and nobody else's business.
            let without = db.query_row(
                "SELECT without_memory AND username = ?2 FROM conversations WHERE id = ?1",
                (id, username),
                |r| r.get(0),
            )?;
            Ok(Some((self.memory_in(db, username, id, &reach)?, without)))
        })
    }

    /// Adds a line that the person wrote in the page itself.
    pub fn add_line(
        &self,
        username: &str,
        project: Option<i64>,
        said: &Said,
    ) -> Result<std::result::Result<i64, MemoryRefusal>> {
        self.write(|db| {
            if let Some(project) = project {
                if self.right(db, username, project)?.is_none() {
                    return Ok(Err(MemoryRefusal::Unknown));
                }
            }
            if count(db, username, project, false)? >= MOST_LINES {
                return Ok(Err(MemoryRefusal::Full));
            }
            self.insert_line(db, username, project, None, false, said)
                .map(Ok)
        })
    }

    fn insert_line(
        &self,
        db: &Transaction<'_>,
        username: &str,
        project: Option<i64>,
        conversation: Option<i64>,
        proposed: bool,
        said: &Said,
    ) -> Result<i64> {
        db.execute(
            "INSERT INTO memory_lines (username, project_id, conversation_id, proposed,
                 line_sealed, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            (
                username,
                project,
                conversation,
                proposed,
                self.seal_line(username, said)?,
                now(),
            ),
        )?;
        Ok(db.last_insert_rowid())
    }

    fn seal_line(&self, username: &str, said: &Said) -> Result<Vec<u8>> {
        let text = zeroize::Zeroizing::new(serde_json::to_vec(said)?);
        Ok(self.keys.seal(&line_place(username), &text)?)
    }

    /// Proposes lines that come from a conversation, for the memory of its
    /// project. Nothing is proposed where no memory is used any more, or twice. `read_to`
    /// is the last message that was read for it. Returns what was added.
    pub fn propose_lines(
        &self,
        username: &str,
        id: i64,
        project: Option<i64>,
        read_to: Option<i64>,
        lines: &[Said],
    ) -> Result<Vec<Line>> {
        self.write(|db| {
            let reach = self.reach(db, username, id)?;
            let Some(reach) = reach.filter(|reach| reach.project_id == project) else {
                return Ok(Vec::new());
            };
            if self.memory_in(db, username, id, &reach)?.is_none() {
                return Ok(Vec::new());
            }
            let mut known = self.lines_of(db, username, project)?;
            let mut added = Vec::new();
            for said in lines {
                let same = |line: &Line| folded(&line.said.text) == folded(&said.text);
                let waiting = known.iter().filter(|line| line.proposed).count();
                if known.iter().any(same) || waiting >= MOST_PROPOSED {
                    continue;
                }
                let line = self.insert_line(db, username, project, Some(id), true, said)?;
                let line = self.line(db, username, line)?;
                known.extend(line.clone());
                added.extend(line);
            }
            if let Some(read_to) = read_to {
                db.execute(
                    "UPDATE conversations SET remembered_to = max(remembered_to, ?2)
                     WHERE id = ?1",
                    (id, read_to),
                )?;
            }
            Ok(added)
        })
    }

    /// A line of this person, in a project that is still open to them.
    fn line(&self, db: &Connection, username: &str, id: i64) -> Result<Option<Line>> {
        let mut query = db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM memory_lines WHERE id = ?1 AND username = ?2"
        ))?;
        let mut rows = query.query((id, username))?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        if let Some(project) = row.get(1)? {
            if self.right(db, username, project)?.is_none() {
                return Ok(None);
            }
        }
        self.open_line(row).map(Some)
    }

    pub fn memory_line(&self, username: &str, id: i64) -> Result<Option<Line>> {
        self.read(|db| self.line(db, username, id))
    }

    /// Rewrites a line, which keeps its place.
    pub fn change_line(&self, username: &str, id: i64, said: &Said) -> Result<Option<Line>> {
        let changed = self.write(|db| {
            let Some(line) = self.line(db, username, id)? else {
                return Ok(None);
            };
            db.execute(
                "UPDATE memory_lines SET line_sealed = ?2, updated_at = ?3 WHERE id = ?1",
                (id, self.seal_line(username, said)?, now()),
            )?;
            if !line.proposed {
                self.forget_values(db, username, line.project_id)?;
            }
            self.line(db, username, id)
        })?;
        self.forget_deleted()?;
        Ok(changed)
    }

    /// Answers the proposals: those to keep and those to throw away, all or
    /// nothing. Lines that are gone are ignored: another window answered.
    pub fn answer_lines(
        &self,
        username: &str,
        keep: &[i64],
        drop: &[i64],
    ) -> Result<std::result::Result<(), MemoryRefusal>> {
        let mut connection = self.lock();
        let db = connection.transaction()?;
        for id in keep {
            let Some(line) = self.line(&db, username, *id)?.filter(|line| line.proposed) else {
                continue;
            };
            if count(&db, username, line.project_id, false)? >= MOST_LINES {
                db.rollback()?;
                return Ok(Err(MemoryRefusal::Full));
            }
            db.execute(
                "UPDATE memory_lines SET proposed = 0, updated_at = ?2 WHERE id = ?1",
                (id, now()),
            )?;
        }
        for id in drop {
            db.execute(
                "DELETE FROM memory_lines WHERE id = ?1 AND username = ?2 AND proposed",
                (id, username),
            )?;
        }
        db.commit()?;
        std::mem::drop(connection);
        self.forget_deleted()?;
        Ok(Ok(()))
    }

    /// Returns false when the person has no such line.
    pub fn delete_line(&self, username: &str, id: i64) -> Result<bool> {
        let deleted = self.write(|db| {
            let Some(line) = self.line(db, username, id)? else {
                return Ok(false);
            };
            db.execute("DELETE FROM memory_lines WHERE id = ?1", [id])?;
            if !line.proposed {
                self.forget_values(db, username, line.project_id)?;
            }
            Ok(true)
        })?;
        self.forget_deleted()?;
        Ok(deleted)
    }

    /// Erases every line of a person, or only those of the projects that they
    /// lost. Returns how many.
    pub fn erase_memory(&self, username: &str, only_closed: bool) -> Result<usize> {
        let erased = self.write(|db| {
            let mut query =
                db.prepare("SELECT DISTINCT project_id FROM memory_lines WHERE username = ?1")?;
            let places: Vec<Option<i64>> = query
                .query_map([username], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut erased = 0;
            for project in places {
                let open = match project {
                    Some(project) => self.right(db, username, project)?.is_some(),
                    None => true,
                };
                if only_closed && open {
                    continue;
                }
                erased += db.execute(
                    "DELETE FROM memory_lines WHERE username = ?1 AND project_id IS ?2",
                    (username, project),
                )?;
                self.forget_values(db, username, project)?;
            }
            Ok(erased)
        })?;
        self.forget_deleted()?;
        Ok(erased)
    }

    /// Before a conversation is deleted: what was only proposed goes with it,
    /// what the person kept goes when they say so.
    pub(super) fn delete_lines_from(
        &self,
        db: &Transaction<'_>,
        username: &str,
        id: i64,
        kept_too: bool,
    ) -> Result<()> {
        let sql = "DELETE FROM memory_lines WHERE conversation_id = ?1 AND proposed";
        db.execute(sql, [id])?;
        if !kept_too {
            return Ok(());
        }
        let mut query = db.prepare(
            "DELETE FROM memory_lines WHERE conversation_id = ?1 AND username = ?2
             RETURNING project_id",
        )?;
        let mut places: Vec<Option<i64>> = query
            .query_map((id, username), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        places.sort_unstable();
        places.dedup();
        for project in places {
            self.forget_values(db, username, project)?;
        }
        Ok(())
    }

    /// The lines that a person kept from a conversation.
    pub fn lines_from(&self, username: &str, id: i64) -> Result<usize> {
        self.read(|db| {
            let kept: i64 = db.query_row(
                "SELECT count(*) FROM memory_lines
                 WHERE conversation_id = ?1 AND username = ?2 AND NOT proposed",
                (id, username),
                |r| r.get(0),
            )?;
            Ok(usize::try_from(kept).unwrap_or(0))
        })
    }

    /// A mapping that received a memory still knows it: the model could write
    /// any token. What no message uses leaves the mappings with the line.
    fn forget_values(
        &self,
        db: &Transaction<'_>,
        username: &str,
        project: Option<i64>,
    ) -> Result<()> {
        let mut query =
            db.prepare("SELECT id FROM conversations WHERE username = ?1 AND project_id IS ?2")?;
        let ids: Vec<i64> = query
            .query_map((username, project), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.into_iter()
            .try_for_each(|id| self.forget_memory_in(db, id))
    }

    /// The same for one conversation, before other people read it or before it
    /// moves.
    pub(super) fn forget_memory_in(&self, db: &Transaction<'_>, id: i64) -> Result<()> {
        let used = db
            .prepare_cached("SELECT 1 FROM messages WHERE conversation_id = ?1 AND memory > 0")?
            .exists([id])?;
        if used {
            self.prune_conversation(db, id)?;
        }
        Ok(())
    }

    /// Where to look for something to remember: who, and in which
    /// conversation. Quiet since `before`, with words that were typed after
    /// the memory was turned on, and only for people who are still signed in
    /// somewhere: nothing is spent for those who left.
    pub fn quiet_conversations(&self, before: f64, most: usize) -> Result<Vec<(String, i64)>> {
        self.read(|db| {
            if !self.allows_memory(db)? {
                return Ok(Vec::new());
            }
            let mut query = db.prepare_cached(
                "SELECT u.username, c.id FROM users u
                 JOIN conversations c ON c.username = u.username
                 WHERE u.memory_since IS NOT NULL AND NOT c.without_memory AND NOT c.shared
                     AND EXISTS (SELECT 1 FROM web_sessions s
                         WHERE s.username = u.username AND s.expires_at > ?1)
                     AND EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = c.id
                         AND m.role = 'user' AND m.id > c.remembered_to
                         AND m.created_at >= u.memory_since)
                     AND NOT EXISTS (SELECT 1 FROM messages m
                         WHERE m.conversation_id = c.id AND m.created_at > ?2)
                 ORDER BY c.id DESC LIMIT ?3",
            )?;
            let most = i64::try_from(most).unwrap_or(i64::MAX);
            let rows = query.query_map((now(), before, most), |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// What a person said in a conversation, with what their memory holds
    /// already. `None` where no memory is used, or when enough lines wait for
    /// an answer.
    pub fn past_to_remember(&self, username: &str, id: i64) -> Result<Option<Past>> {
        let Some(thread) = self.thread(username, id, 0)? else {
            return Ok(None);
        };
        self.read(|db| {
            let Some(since) = self.memory_since(db, username)? else {
                return Ok(None);
            };
            if self.memory_in(db, username, id, &thread.reach)?.is_none() {
                return Ok(None);
            }
            let project = thread.reach.project_id;
            let lines = self.lines_of(db, username, project)?;
            if lines.iter().filter(|line| line.proposed).count() >= MOST_PROPOSED {
                return Ok(None);
            }
            let read_to = db.query_row(
                "SELECT remembered_to FROM conversations WHERE id = ?1",
                [id],
                |r| r.get(0),
            )?;
            Ok(Some(Past {
                project,
                messages: thread.messages,
                session: thread.session,
                read_to,
                since,
                lines,
            }))
        })
    }
}

fn chosen(db: &Connection, username: &str) -> Result<Option<f64>> {
    Ok(db
        .prepare_cached("SELECT memory_since FROM users WHERE username = ?1")?
        .query_row([username], |r| r.get(0))
        .optional()?
        .flatten())
}

fn count(db: &Connection, username: &str, project: Option<i64>, proposed: bool) -> Result<usize> {
    let count: i64 = db
        .prepare_cached(
            "SELECT count(*) FROM memory_lines
             WHERE username = ?1 AND project_id IS ?2 AND proposed = ?3",
        )?
        .query_row((username, project, proposed), |r| r.get(0))?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

/// Same form as in the rotation list: SQLite compares names the same way.
fn line_place(username: &str) -> String {
    place(LINE, username.to_ascii_lowercase())
}

/// Two lines that only differ by their case, spaces or final stop are one.
fn folded(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").trim_end_matches('.').to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::store::{Basis, DbError, Marks, Role, DATABASE};

    fn said(text: &str) -> Said {
        Said {
            text: text.into(),
            known: BTreeMap::new(),
        }
    }

    fn ready(directory: &Path) -> Store {
        let store = Store::open(directory, None).unwrap();
        store.create_local_user("alice", "x", Role::User).unwrap();
        store.allow_memory(true).unwrap();
        store.turn_memory("alice", true).unwrap();
        store
    }

    /// A line may be erased, corrected or added while a message is being
    /// prepared with the others.
    #[test]
    fn a_message_prepared_with_an_old_memory_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = ready(dir.path());
        let line = store.add_line("alice", None, &said("Lyon")).unwrap();
        let line = line.unwrap();
        let chat = store.create_conversation("alice", "t", true, None, true);
        let chat = chat.unwrap().unwrap();
        let read = || store.memory_to_come("alice", None).unwrap();
        let send = |memory: &[Line]| {
            let basis = Basis {
                project: None,
                shared: false,
                memory,
            };
            let mask = |_: &mut Session| Ok(("text".to_owned(), ()));
            store.add_user_message("alice", chat, &basis, "t", (false, Marks::default()), mask)
        };
        let refused = |memory: &[Line]| matches!(send(memory), Err(DbError::MemoryChanged));

        let memory = read().unwrap();
        assert!(send(&memory).unwrap().is_some());
        assert!(refused(&[]));
        store.change_line("alice", line, &said("Nantes")).unwrap();
        assert!(refused(&memory), "corrected meanwhile");
        let memory = read().unwrap();
        assert!(store.delete_line("alice", line).unwrap());
        assert!(refused(&memory), "erased meanwhile");
        store
            .add_line("alice", None, &said("Lyon"))
            .unwrap()
            .unwrap();
        let memory = read().unwrap();
        store.turn_memory("alice", false).unwrap();
        assert!(refused(&memory), "switched off meanwhile");
        assert!(read().is_none() && send(&[]).unwrap().is_some());
    }

    /// Not even encrypted, in the database or beside it.
    #[test]
    fn an_erased_line_leaves_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = ready(dir.path());
        let id = store.add_line("alice", None, &said("Lyon")).unwrap();
        let id = id.unwrap();
        let sealed = |id: i64| -> Vec<u8> {
            let sql = "SELECT line_sealed FROM memory_lines WHERE id = ?1";
            store
                .read(|db| Ok(db.query_row(sql, [id], |r| r.get(0))?))
                .unwrap()
        };
        let on_disk = |sealed: &[u8]| {
            ["", "-wal"].iter().any(|suffix| {
                let path = dir.path().join(format!("{DATABASE}{suffix}"));
                let bytes = std::fs::read(path).unwrap_or_default();
                bytes.windows(sealed.len()).any(|part| part == sealed)
            })
        };
        let first = sealed(id);
        assert!(on_disk(&first));
        store.change_line("alice", id, &said("Nantes")).unwrap();
        let second = sealed(id);
        assert!(!on_disk(&first) && on_disk(&second));
        store.delete_line("alice", id).unwrap();
        assert!(!on_disk(&second));
        let chat = store.create_conversation("alice", "t", true, None, true);
        let chat = chat.unwrap().unwrap();
        let proposed = store.propose_lines("alice", chat, None, None, &[said("Lille")]);
        let third = sealed(proposed.unwrap()[0].id);
        store
            .answer_lines("alice", &[], &[id, id + 1])
            .unwrap()
            .unwrap();
        assert!(!on_disk(&third), "a line thrown away too");
    }
}
