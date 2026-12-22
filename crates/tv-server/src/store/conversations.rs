//! Conversations, their messages and their mappings. Every operation names
//! the user, and what they may do is read in the same transaction as the data:
//! see [`Reach`].

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use tv_core::Session;

use super::memory::Line;
use super::projects::{allowed, Allowed};
use super::terms::zero_or_one;
use crate::tools::Step;

use super::{now, place, DbError, ProjectContent, ProjectRefusal, Result, Right, Store, Used};

const TITLE: &str = "conversations.title_sealed";
pub(super) const MAPPING: &str = "conversations.mapping_sealed";
pub(super) const CONTENT: &str = "messages.content_sealed";
/// `messages.connection_id` of a reply paid by the user's own account.
pub const PERSONAL: i64 = 0;

#[derive(Debug, Clone, Serialize)]
pub struct Conversation {
    pub id: i64,
    pub title: String,
    pub created_at: f64,
    /// For its author only.
    #[serde(serialize_with = "zero_or_one")]
    pub favorite: bool,
    pub project_id: Option<i64>,
    pub author: String,
    /// Open to everybody who may use the project.
    pub shared: bool,
    /// Holds a message of somebody else that this user has not seen.
    pub unread: bool,
    /// Its author opened it without their memory. Nobody else is told.
    pub without_memory: bool,
}

/// What a user may do with a conversation. `None` stands for a conversation
/// that must not exist for them.
///
/// A private conversation is for its author alone. A shared one is for
/// everybody who may use the project now, its author included: who loses the
/// project reads nothing any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reach {
    pub author: String,
    pub project_id: Option<i64>,
    pub shared: bool,
    /// Shared, or holding messages of several people from the time it was.
    pub joint: bool,
    /// May rename, close and delete it: the author, or the owner of the
    /// project once the author has lost it.
    pub keeper: bool,
    /// May go on receiving it. False for a private conversation whose project
    /// is lost: what it holds stays readable, nothing new comes.
    #[serde(skip)]
    pub open: bool,
}

/// A conversation as one user reads it.
pub struct Thread {
    pub title: String,
    pub reach: Reach,
    pub messages: Vec<Message>,
    /// Mapping of the conversation, and of no other.
    pub session: Session,
}

/// `None` leaves a field as it is.
#[derive(Debug, Default)]
pub struct ConversationChange {
    pub title: Option<String>,
    pub favorite: Option<bool>,
    /// `Some(None)`: out of any project.
    pub project: Option<Option<i64>>,
    pub shared: Option<bool>,
    /// Whether the memory of the author is used in it.
    pub memory: Option<bool>,
}

/// What its readers must know about a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks {
    /// The reply was cut before its end.
    pub truncated: bool,
    pub left_out: Option<LeftOut>,
    /// Lines of the memory of its author that went with it.
    pub memory: usize,
    /// The page saw a whole text being pasted into it.
    pub pasted: bool,
    /// The question carries the text of a file: see
    /// [`crate::attached::Attached::read`].
    pub document: bool,
}

/// Tools that the provider refused: the reply was made without them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    Tools,
    Connectors,
}

impl LeftOut {
    fn id(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Connectors => "connectors",
        }
    }
}

/// What a message was prepared with. Nothing is stored once it is out of date.
pub struct Basis<'a> {
    pub project: Option<&'a ProjectContent>,
    pub shared: bool,
    pub memory: &'a [Line],
}

#[derive(Debug, Clone)]
pub struct Message {
    pub id: i64,
    pub from_user: bool,
    /// Who wrote it, or who asked for this reply.
    pub author: String,
    /// As exchanged with the provider: tokens in place of real values, unless
    /// `clear`.
    pub content: String,
    pub clear: bool,
    pub created_at: f64,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// Company connection that paid for a reply, or [`PERSONAL`].
    pub connection_id: Option<i64>,
    /// Project items that a reply could read.
    pub knowledge: Option<Used>,
    /// What a reply asked of the tools. On the question when no reply came.
    pub steps: Vec<Step>,
    pub marks: Marks,
}

/// A reply to store.
pub struct Reply<'a> {
    pub content: &'a str,
    pub clear: bool,
    pub provider: &'a str,
    pub model: &'a str,
    pub connection_id: i64,
    pub knowledge: Option<&'a Used>,
    pub marks: Marks,
}

/// With ?1 the user.
const LISTED: &str = "SELECT c.id, c.title_sealed, c.created_at,
         c.favorite AND c.username = ?1, c.project_id, c.username, c.shared,
         c.shared AND EXISTS (
             SELECT 1 FROM messages m WHERE m.conversation_id = c.id AND m.author <> ?1
             AND m.id > coalesce((SELECT r.read_to FROM conversation_reads r
                 WHERE r.conversation_id = c.id AND r.username = ?1), 0)),
         c.without_memory AND c.username = ?1
     FROM conversations c";

impl Store {
    /// The conversations of this user, and the shared ones they wrote in.
    pub fn conversations(&self, username: &str) -> Result<Vec<Conversation>> {
        self.read(|db| {
            self.list_conversations(
                db,
                username,
                "c.username = ?1 OR c.shared AND ?2 IS NULL AND EXISTS (
                     SELECT 1 FROM messages m WHERE m.conversation_id = c.id AND m.author = ?1)",
                None,
            )
        })
    }

    /// The conversations of this user in a project, and those that the others
    /// share. Never a private one of somebody else.
    pub fn project_conversations(
        &self,
        username: &str,
        project: i64,
    ) -> Result<Allowed<Vec<Conversation>>> {
        self.read(|db| {
            allowed!(self.require(db, username, project, Right::Use));
            let mine = "c.project_id = ?2 AND (c.username = ?1 OR c.shared)";
            self.list_conversations(db, username, mine, Some(project))
                .map(Ok)
        })
    }

    fn list_conversations(
        &self,
        db: &Connection,
        username: &str,
        which: &str,
        project: Option<i64>,
    ) -> Result<Vec<Conversation>> {
        let mut query = db.prepare(&format!(
            "{LISTED} WHERE {which} ORDER BY 4 DESC, c.created_at DESC, c.id DESC"
        ))?;
        let rows: Vec<(Vec<u8>, Conversation)> = query
            .query_map((username, project), |r| {
                Ok((
                    r.get(1)?,
                    Conversation {
                        id: r.get(0)?,
                        title: String::new(),
                        created_at: r.get(2)?,
                        favorite: r.get(3)?,
                        project_id: r.get(4)?,
                        author: r.get(5)?,
                        shared: r.get(6)?,
                        unread: r.get(7)?,
                        without_memory: r.get(8)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut listed = Vec::with_capacity(rows.len());
        for (sealed, conversation) in rows {
            // Nothing is decrypted for who may not read it.
            if conversation.shared && self.reach(db, username, conversation.id)?.is_none() {
                continue;
            }
            let place = title_place(&conversation.author);
            listed.push(Conversation {
                title: self.keys.open_text(&place, &sealed)?,
                ..conversation
            });
        }
        Ok(listed)
    }

    /// `untitled` lets the first message replace the title. `memory`: the
    /// memory of its author may be used in it.
    pub fn create_conversation(
        &self,
        username: &str,
        title: &str,
        untitled: bool,
        project: Option<i64>,
        memory: bool,
    ) -> Result<Allowed<i64>> {
        let title = self.keys.seal(&title_place(username), title.as_bytes())?;
        self.change(|db| {
            if let Some(project) = project {
                allowed!(self.require(db, username, project, Right::Use));
            }
            db.execute(
                "INSERT INTO conversations (username, title_sealed, untitled, created_at,
                     project_id, without_memory)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (username, title, untitled, now(), project, !memory),
            )?;
            Ok(Ok(db.last_insert_rowid()))
        })
    }

    /// The one place that tells who reaches a conversation.
    pub(super) fn reach(&self, db: &Connection, username: &str, id: i64) -> Result<Option<Reach>> {
        // Where everybody may use a project, an account that is gone must not.
        let row: Option<(Reach, bool, bool)> = db
            .prepare_cached(
                "SELECT c.username, c.project_id, c.shared,
                     c.shared OR EXISTS (SELECT 1 FROM messages m
                         WHERE m.conversation_id = c.id AND m.author <> c.username),
                     c.username = ?1,
                     p.username IS NOT NULL AND p.username = ?1
                 FROM conversations c LEFT JOIN projects p ON p.id = c.project_id
                 WHERE c.id = ?2 AND EXISTS (SELECT 1 FROM users u WHERE u.username = ?1)",
            )?
            .query_row((username, id), |r| {
                let reach = Reach {
                    author: r.get(0)?,
                    project_id: r.get(1)?,
                    shared: r.get(2)?,
                    joint: r.get(3)?,
                    keeper: false,
                    open: false,
                };
                Ok((reach, r.get(4)?, r.get(5)?))
            })
            .optional()?;
        let Some((mut reach, is_author, owns_project)) = row else {
            return Ok(None);
        };
        let may_use = |name: &str| match reach.project_id {
            Some(project) => Ok(self.right(db, name, project)?.is_some()),
            None => Ok::<_, DbError>(!reach.shared),
        };
        let open = may_use(username)?;
        let keeper = is_author || (owns_project && !may_use(&reach.author)?);
        let reads = if reach.shared { open } else { is_author };
        reach.open = open;
        reach.keeper = keeper;
        Ok(reads.then_some(reach))
    }

    /// Whether the user may go on receiving a conversation. `token` is the web
    /// session that asked for it, if one did.
    pub fn may_follow(&self, username: &str, token: Option<&str>, id: i64) -> Result<bool> {
        if let Some(token) = token {
            let user = self.web_session_user(token)?;
            if !user.is_some_and(|user| user.username.eq_ignore_ascii_case(username)) {
                return Ok(false);
            }
        } else if !self.is_open(username)? {
            return Ok(false);
        }
        let reach = self.read(|db| self.reach(db, username, id))?;
        Ok(reach.is_some_and(|reach| reach.open))
    }

    pub fn conversation_reach(&self, username: &str, id: i64) -> Result<Option<Reach>> {
        self.read(|db| self.reach(db, username, id))
    }

    /// Changes everything that is asked, or nothing.
    pub fn change_conversation(
        &self,
        username: &str,
        id: i64,
        change: &ConversationChange,
    ) -> Result<Allowed<()>> {
        self.change(|db| {
            let Some(reach) = self.reach(db, username, id)? else {
                return Ok(Err(ProjectRefusal::Unknown));
            };
            let is_author = reach.author.eq_ignore_ascii_case(username);
            let theirs = change.favorite.is_some() || change.memory.is_some();
            if !reach.keeper || (!is_author && theirs) {
                return Ok(Err(ProjectRefusal::ReadOnly));
            }
            if let Some(project) = change.project.filter(|new| *new != reach.project_id) {
                allowed!(self.move_conversation(db, username, id, &reach, project));
            }
            if let Some(title) = &change.title {
                let place = title_place(&reach.author);
                db.execute(
                    "UPDATE conversations SET title_sealed = ?2, untitled = 0 WHERE id = ?1",
                    (id, self.keys.seal(&place, title.as_bytes())?),
                )?;
            }
            if let Some(favorite) = change.favorite {
                db.execute(
                    "UPDATE conversations SET favorite = ?2 WHERE id = ?1",
                    (id, favorite),
                )?;
            }
            if let Some(memory) = change.memory {
                db.execute(
                    "UPDATE conversations SET without_memory = ?2 WHERE id = ?1",
                    (id, !memory),
                )?;
            }
            if let Some(shared) = change.shared.filter(|new| *new != reach.shared) {
                if shared {
                    allowed!(self.check_others(db, id));
                    // They could ask the model for any token of it.
                    self.forget_memory_in(db, id)?;
                } else if !is_author {
                    // The author is gone: who closes it keeps it.
                    self.give_conversation(db, id, &reach.author, username)?;
                }
                db.execute(
                    "UPDATE conversations SET shared = ?2 WHERE id = ?1",
                    (id, shared),
                )?;
                self.rights_changed(db);
            }
            Ok(Ok(()))
        })
    }

    /// Moves a conversation to a project, or out of any. What several people
    /// wrote never goes to other people.
    fn move_conversation(
        &self,
        db: &Transaction<'_>,
        username: &str,
        id: i64,
        reach: &Reach,
        project: Option<i64>,
    ) -> Result<Allowed<()>> {
        if reach.shared || (reach.joint && project.is_some()) {
            return Ok(Err(ProjectRefusal::ChatShared));
        }
        if let Some(project) = project {
            allowed!(self.require(db, username, project, Right::Use));
        }
        if reach.project_id.is_some() {
            self.prune_conversation(db, id)?;
        } else {
            self.forget_memory_in(db, id)?;
        }
        db.execute(
            "UPDATE conversations SET project_id = ?2 WHERE id = ?1",
            (id, project),
        )?;
        // It now reads other documents.
        db.execute(
            "UPDATE conversation_tools SET trusted = 0 WHERE conversation_id = ?1",
            [id],
        )?;
        self.rights_changed(db);
        Ok(Ok(()))
    }

    /// Refuses to share a conversation that nobody else could open.
    fn check_others(&self, db: &Connection, id: i64) -> Result<Allowed<()>> {
        let project: Option<bool> = db
            .query_row(
                "SELECT p.everyone IS NOT NULL
                     OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = p.id)
                 FROM conversations c JOIN projects p ON p.id = c.project_id WHERE c.id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if project != Some(true) {
            return Ok(Err(ProjectRefusal::NothingToShare));
        }
        if !self.rules(db)?.sharing {
            return Ok(Err(ProjectRefusal::SharingOff));
        }
        Ok(Ok(()))
    }

    /// Makes somebody else the author of a conversation, not of its messages.
    pub(super) fn give_conversation(
        &self,
        db: &Transaction<'_>,
        id: i64,
        from: &str,
        to: &str,
    ) -> Result<()> {
        let sealed: Vec<u8> = db.query_row(
            "SELECT title_sealed FROM conversations WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let title = self.keys.open_text(&title_place(from), &sealed)?;
        db.execute(
            "UPDATE conversations SET username = ?2, title_sealed = ?3, favorite = 0
             WHERE id = ?1",
            (id, to, self.keys.seal(&title_place(to), title.as_bytes())?),
        )?;
        Ok(())
    }

    /// Before an account disappears: the conversations that it shared belong
    /// to the members of the project.
    pub(super) fn give_shared_conversations(
        &self,
        db: &Transaction<'_>,
        username: &str,
    ) -> Result<()> {
        let mut query = db.prepare(
            "SELECT c.id, c.username, p.username FROM conversations c
             JOIN projects p ON p.id = c.project_id
             WHERE c.username = ?1 AND c.shared AND p.username <> ?1",
        )?;
        let rows: Vec<(i64, String, String)> = query
            .query_map([username], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, author, owner) in rows {
            self.give_conversation(db, id, &author, &owner)?;
        }
        Ok(())
    }

    /// `memory`: also erases what the user kept from it.
    pub fn delete_conversation(
        &self,
        username: &str,
        id: i64,
        memory: bool,
    ) -> Result<Allowed<()>> {
        self.change(|db| {
            match self.reach(db, username, id)? {
                None => return Ok(Err(ProjectRefusal::Unknown)),
                Some(reach) if !reach.keeper => return Ok(Err(ProjectRefusal::ReadOnly)),
                Some(_) => {}
            }
            self.delete_lines_from(db, username, id, memory)?;
            db.execute("DELETE FROM conversations WHERE id = ?1", [id])?;
            self.rights_changed(db);
            Ok(Ok(()))
        })
    }

    /// Remembers that the user has seen a conversation up to this message.
    /// Returns false when they have no such conversation.
    pub fn read_conversation(&self, username: &str, id: i64, up_to: i64) -> Result<bool> {
        self.write(|db| {
            if self.reach(db, username, id)?.is_none() {
                return Ok(false);
            }
            mark_read(db, username, id, up_to)?;
            Ok(true)
        })
    }

    /// A conversation with the messages that come after `after`.
    pub fn thread(&self, username: &str, id: i64, after: i64) -> Result<Option<Thread>> {
        self.read(|db| {
            let Some(reach) = self.reach(db, username, id)? else {
                return Ok(None);
            };
            let sealed: Vec<u8> = db.query_row(
                "SELECT title_sealed FROM conversations WHERE id = ?1",
                [id],
                |r| r.get(0),
            )?;
            let title = self.keys.open_text(&title_place(&reach.author), &sealed)?;
            Ok(Some(Thread {
                title,
                messages: self.read_messages(db, id, after)?,
                session: self.read_mapping(db, id)?,
                reach,
            }))
        })
    }

    fn read_messages(&self, db: &Connection, id: i64, after: i64) -> Result<Vec<Message>> {
        let mut query = db.prepare_cached(
            "SELECT id, content_sealed, role, author, clear, created_at, provider, model,
                 connection_id, knowledge, truncated, left_out, memory, pasted, document
             FROM messages WHERE conversation_id = ?1 AND id > ?2 ORDER BY id",
        )?;
        let rows = query.query_map((id, after), |r| {
            Ok((
                r.get::<_, Vec<u8>>(1)?,
                Message {
                    id: r.get(0)?,
                    from_user: r.get::<_, String>(2)? == "user",
                    author: r.get(3)?,
                    content: String::new(),
                    clear: r.get(4)?,
                    created_at: r.get(5)?,
                    provider: r.get(6)?,
                    model: r.get(7)?,
                    connection_id: r.get(8)?,
                    knowledge: r
                        .get::<_, Option<String>>(9)?
                        .and_then(|used| serde_json::from_str(&used).ok()),
                    steps: Vec::new(),
                    marks: Marks {
                        truncated: r.get(10)?,
                        left_out: match r.get::<_, Option<String>>(11)?.as_deref() {
                            None => None,
                            Some("connectors") => Some(LeftOut::Connectors),
                            Some(_) => Some(LeftOut::Tools),
                        },
                        memory: usize::try_from(r.get::<_, i64>(12)?).unwrap_or(0),
                        pasted: r.get(13)?,
                        document: r.get(14)?,
                    },
                },
            ))
        })?;
        let place = place(CONTENT, id);
        let mut steps = self.read_steps(db, id)?;
        rows.map(|row| {
            let (sealed, message) = row?;
            let content = self.keys.open_text(&place, &sealed)?;
            let steps = steps.remove(&message.id).unwrap_or_default();
            Ok(Message {
                content,
                steps,
                ..message
            })
        })
        .collect()
    }

    /// Mapping of a conversation, empty when nothing was masked yet.
    pub(super) fn read_mapping(&self, db: &Connection, id: i64) -> Result<Session> {
        let sealed: Option<Vec<u8>> = db.query_row(
            "SELECT mapping_sealed FROM conversations WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?;
        match sealed {
            Some(sealed) => self.open_session(&place(MAPPING, id), &sealed),
            None => Ok(Session::new()),
        }
    }

    /// Adds a message of the user. `mask` turns it into what may be sent and
    /// completes the mapping: both are saved together, before anything leaves
    /// the server. Returns the identifier of the message, `None` when the user
    /// has no such conversation. Fails when the `basis` of the message is out
    /// of date: the mapping must never hold values that the user can no longer
    /// read, nobody may read a message that was written for fewer people, and
    /// a line that was just erased must not be used once more.
    pub fn add_user_message<T>(
        &self,
        username: &str,
        id: i64,
        basis: &Basis<'_>,
        auto_title: &str,
        (clear, marks): (bool, Marks),
        mask: impl FnOnce(&mut Session) -> Result<(String, T)>,
    ) -> Result<Option<(i64, T)>> {
        let Basis {
            project,
            shared,
            memory,
        } = *basis;
        self.write(|db| {
            let Some(reach) = self.reach(db, username, id)? else {
                return Ok(None);
            };
            let mut fresh =
                reach.project_id == project.map(|project| project.id) && reach.shared == shared;
            if let Some(project) = project {
                let revision = "SELECT 1 FROM projects WHERE id = ?1 AND revision = ?2";
                fresh = fresh
                    && reach.open
                    && db
                        .prepare_cached(revision)?
                        .exists((project.id, project.revision))?;
            }
            if !fresh {
                return Err(DbError::ProjectChanged);
            }
            let lines = self.memory_in(db, username, id, &reach)?;
            if lines.as_deref().unwrap_or_default() != memory {
                return Err(DbError::MemoryChanged);
            }
            let mut session = self.read_mapping(db, id)?;
            let (content, rest) = mask(&mut session)?;
            let title = title_place(&reach.author);
            let title = self.keys.seal(&title, auto_title.as_bytes())?;
            db.execute(
                "UPDATE conversations SET mapping_sealed = ?2,
                     title_sealed = iif(untitled, ?3, title_sealed), untitled = 0
                 WHERE id = ?1",
                (id, self.seal_session(&place(MAPPING, id), &session)?, title),
            )?;
            let marks = Marks {
                memory: memory.len(),
                ..marks
            };
            let text = (content.as_str(), clear, marks);
            let message = self.insert_message(db, username, id, "user", text, None)?;
            if shared {
                // Who writes has seen what comes before.
                mark_read(db, username, id, message)?;
            }
            Ok(Some((message, rest)))
        })
    }

    /// `username` asked for the reply to this question. It is kept even if they cannot read the
    /// conversation any more: it belongs to those who can. `None` when the
    /// conversation was deleted in the meantime.
    pub fn add_reply(
        &self,
        username: &str,
        id: i64,
        question: i64,
        reply: &Reply<'_>,
    ) -> Result<Option<i64>> {
        self.write(|db| {
            let exists = db
                .prepare_cached("SELECT 1 FROM conversations WHERE id = ?1")?
                .exists([id])?;
            if !exists {
                return Ok(None);
            }
            let text = (reply.content, reply.clear, reply.marks);
            let stored = self.insert_message(db, username, id, "assistant", text, Some(reply))?;
            self.give_steps(db, question, stored)?;
            Ok(Some(stored))
        })
    }

    fn insert_message(
        &self,
        db: &Transaction<'_>,
        author: &str,
        id: i64,
        role: &str,
        (content, clear, marks): (&str, bool, Marks),
        reply: Option<&Reply<'_>>,
    ) -> Result<i64> {
        db.execute(
            "INSERT INTO messages (conversation_id, role, content_sealed, clear, created_at,
                 provider, model, connection_id, knowledge, author, truncated, left_out,
                 memory, pasted, document)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            (
                id,
                role,
                self.keys.seal(&place(CONTENT, id), content.as_bytes())?,
                clear,
                now(),
                reply.map(|r| r.provider),
                reply.map(|r| r.model),
                reply.map(|r| r.connection_id),
                reply
                    .and_then(|r| r.knowledge)
                    .map(serde_json::to_string)
                    .transpose()?,
                author,
                marks.truncated,
                marks.left_out.map(LeftOut::id),
                i64::try_from(marks.memory).unwrap_or(i64::MAX),
                marks.pasted,
                marks.document,
            ),
        )?;
        Ok(db.last_insert_rowid())
    }
}

/// Only up to what exists: the next messages are not read yet.
fn mark_read(db: &Transaction<'_>, username: &str, id: i64, up_to: i64) -> Result<()> {
    db.execute(
        "INSERT INTO conversation_reads
         SELECT ?1, ?2, min(?3, coalesce(max(id), 0)) FROM messages WHERE conversation_id = ?1
         ON CONFLICT DO UPDATE SET read_to = max(read_to, excluded.read_to)",
        (id, username, up_to),
    )?;
    Ok(())
}

#[cfg(test)]
impl Store {
    /// Empty when the user has no such conversation.
    pub fn mapping(&self, username: &str, id: i64) -> Result<Session> {
        let thread = self.thread(username, id, 0)?;
        Ok(thread.map(|thread| thread.session).unwrap_or_default())
    }

    pub fn messages(&self, username: &str, id: i64) -> Result<Option<Vec<Message>>> {
        Ok(self.thread(username, id, 0)?.map(|thread| thread.messages))
    }
}

/// Same form as in the rotation list: SQLite compares names the same way.
fn title_place(username: &str) -> String {
    place(TITLE, username.to_ascii_lowercase())
}
