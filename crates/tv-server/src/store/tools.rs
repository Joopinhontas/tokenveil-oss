//! What the replies asked of the tools, and who turned which tool on.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction};
use tv_core::Session;

use super::connectors::{choose_connectors, chosen_connectors};
use super::conversations::MAPPING;
use super::{place, Result, Store};
use crate::tools::{Choice, ChoiceChange, Step};

const STEP: &str = "tool_steps.step_sealed";

impl Store {
    /// Records what is about to leave. `None` when the conversation is gone.
    pub fn add_step(&self, id: i64, question: i64, step: &Step) -> Result<Option<i64>> {
        self.write(|db| {
            let exists = db
                .prepare_cached("SELECT 1 FROM messages WHERE id = ?1 AND conversation_id = ?2")?
                .exists([question, id])?;
            if !exists {
                return Ok(None);
            }
            db.execute(
                "INSERT INTO tool_steps (conversation_id, question_id, step_sealed)
                 VALUES (?1, ?2, ?3)",
                (id, question, self.seal_step(id, step)?),
            )?;
            Ok(Some(db.last_insert_rowid()))
        })
    }

    pub fn change_step(&self, id: i64, step: &Step) -> Result<()> {
        self.write(|db| self.write_step(db, id, step))
    }

    /// Ends a step with what came back. `mask` completes the mapping of the
    /// conversation: both are saved together, before the model reads anything.
    /// `None` when the user may not go on with the conversation any more.
    pub fn end_step(
        &self,
        username: &str,
        id: i64,
        mask: impl FnOnce(&mut Session) -> Result<Step>,
    ) -> Result<Option<(Step, Session)>> {
        self.write(|db| {
            if !self
                .reach(db, username, id)?
                .is_some_and(|reach| reach.open)
            {
                return Ok(None);
            }
            let mut session = self.read_mapping(db, id)?;
            let step = mask(&mut session)?;
            db.execute(
                "UPDATE conversations SET mapping_sealed = ?2 WHERE id = ?1",
                (id, self.seal_session(&place(MAPPING, id), &session)?),
            )?;
            self.write_step(db, id, &step)?;
            Ok(Some((step, session)))
        })
    }

    fn write_step(&self, db: &Transaction<'_>, id: i64, step: &Step) -> Result<()> {
        db.execute(
            "UPDATE tool_steps SET step_sealed = ?3 WHERE id = ?1 AND conversation_id = ?2",
            (step.id, id, self.seal_step(id, step)?),
        )?;
        Ok(())
    }

    fn seal_step(&self, id: i64, step: &Step) -> Result<Vec<u8>> {
        let text = serde_json::to_vec(step)?;
        Ok(self.keys.seal(&place(STEP, id), &text)?)
    }

    /// The steps of a question now belong to its reply.
    pub(super) fn give_steps(&self, db: &Transaction<'_>, question: i64, reply: i64) -> Result<()> {
        db.execute(
            "UPDATE tool_steps SET reply_id = ?2 WHERE question_id = ?1",
            [question, reply],
        )?;
        Ok(())
    }

    /// The steps of a conversation, by the message that shows them: the reply,
    /// or the question when no reply came.
    pub(super) fn read_steps(&self, db: &Connection, id: i64) -> Result<HashMap<i64, Vec<Step>>> {
        let mut query = db.prepare_cached(
            "SELECT id, coalesce(reply_id, question_id), step_sealed
             FROM tool_steps WHERE conversation_id = ?1 ORDER BY id",
        )?;
        let rows = query.query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        let mut steps: HashMap<i64, Vec<Step>> = HashMap::new();
        for row in rows {
            let (step_id, message, sealed) = row?;
            let text = self.keys.open(&place(STEP, id), &sealed)?;
            let step: Step = serde_json::from_slice(&text)?;
            steps.entry(message).or_default().push(Step {
                id: step_id,
                ..step
            });
        }
        Ok(steps)
    }

    /// What a user turned on in a conversation. `None` when they have no such
    /// conversation.
    pub fn tool_choice(&self, username: &str, id: i64) -> Result<Option<Choice>> {
        self.read(|db| {
            if self.reach(db, username, id)?.is_none() {
                return Ok(None);
            }
            let choice = db
                .prepare_cached(
                    "SELECT web, code, trusted FROM conversation_tools
                     WHERE conversation_id = ?1 AND username = ?2",
                )?
                .query_row((id, username), |r| {
                    Ok(Choice {
                        web: r.get(0)?,
                        code: r.get(1)?,
                        trusted: r.get(2)?,
                        connectors: Vec::new(),
                    })
                })
                .optional()?;
            Ok(Some(Choice {
                connectors: chosen_connectors(db, id, username)?,
                ..choice.unwrap_or_default()
            }))
        })
    }

    /// Returns false when the user has no such conversation.
    pub fn choose_tools(&self, username: &str, id: i64, change: &ChoiceChange) -> Result<bool> {
        self.write(|db| {
            if self.reach(db, username, id)?.is_none() {
                return Ok(false);
            }
            db.execute(
                "INSERT INTO conversation_tools (conversation_id, username, web, code, trusted)
                 VALUES (?1, ?2, coalesce(?3, 0), coalesce(?4, 0), coalesce(?5, 0))
                 ON CONFLICT (conversation_id, username) DO UPDATE SET
                     web = coalesce(?3, web), code = coalesce(?4, code),
                     trusted = coalesce(?5, trusted)",
                (id, username, change.web, change.code, change.trusted),
            )?;
            if let Some(chosen) = &change.connectors {
                choose_connectors(db, id, username, chosen)?;
            }
            Ok(true)
        })
    }

    /// A message brings something that those who accepted every program in
    /// advance have not seen: a document, or the words of somebody else.
    pub fn distrust(&self, id: i64, author: &str, document: bool) -> Result<()> {
        self.write(|db| {
            db.execute(
                "UPDATE conversation_tools SET trusted = 0
                 WHERE conversation_id = ?1 AND trusted AND (?3 OR username <> ?2)",
                (id, author, document),
            )?;
            Ok(())
        })
    }
}

/// The same for all the conversations of a project whose content changed.
pub(super) fn distrust_project(db: &Transaction<'_>, project: i64) -> Result<()> {
    db.execute(
        "UPDATE conversation_tools SET trusted = 0 WHERE trusted AND conversation_id IN
             (SELECT id FROM conversations WHERE project_id = ?1)",
        [project],
    )?;
    Ok(())
}
