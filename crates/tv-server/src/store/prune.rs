//! Takes values out of the mappings of conversations.
//!
//! A conversation of a project knows every value of the instructions and the
//! knowledge, quoted in a reply or not, and a model can be asked to write any
//! token. So a value must leave the mapping when its text leaves the project,
//! and when the conversation leaves the project.

use rusqlite::{OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tv_core::{EntityType, Session};

use super::conversations::{CONTENT, MAPPING};
use super::{place, DbError, Result, Store};

/// Stored form of a [`Session`], as far as needed here. A change of that form
/// is an error, never a value left behind: a part that this code does not
/// know is refused, because it would be dropped or kept without being read.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    entries: Vec<Entry>,
    reserved: Vec<(EntityType, u32)>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    entity: EntityType,
    number: u32,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// Keeps the values whose token is in `texts`. The other tokens are never
/// issued again: a provider may have seen them with another meaning.
fn prune(session: Session, texts: &[String]) -> Result<Session> {
    let (stored, kept) = prune_stored(serde_json::to_value(session)?, texts)?;
    let session: Session = serde_json::from_value(stored)?;
    // Counted by the session itself: values that stayed somewhere else
    // would show here.
    if session.len() != kept {
        let left = serde::de::Error::custom("values are left after pruning");
        return Err(DbError::Malformed(left));
    }
    Ok(session)
}

/// The same on the stored form, with the number of values kept.
fn prune_stored(session: Value, texts: &[String]) -> Result<(Value, usize)> {
    let texts: Vec<String> = texts.iter().map(|text| comparable(text)).collect();
    let mut stored: Stored = serde_json::from_value(session)?;
    let (kept, dropped): (Vec<Entry>, Vec<Entry>) =
        stored.entries.into_iter().partition(|entry: &Entry| {
            let name = format!("{}_{}", entry.entity.as_str(), entry.number);
            texts.iter().any(|text| mentions(text, &name))
        });
    let count = kept.len();
    stored.entries = kept;
    let dropped = dropped
        .into_iter()
        .map(|entry| (entry.entity, entry.number));
    stored.reserved.extend(dropped);
    Ok((serde_json::to_value(stored)?, count))
}

/// A model may change the case of a token or escape it. Reading too much as a
/// token only keeps a value that the conversation already had.
fn comparable(text: &str) -> String {
    text.chars()
        .filter(|c| *c != '\\' && !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

fn mentions(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let after = text[at + name.len()..].chars().next();
        !after.is_some_and(|c| c.is_ascii_digit())
    })
}

impl Store {
    /// Forgets the values that the messages of a conversation do not use.
    pub(super) fn prune_conversation(&self, db: &Transaction<'_>, id: i64) -> Result<()> {
        let sealed: Option<Vec<u8>> = db
            .query_row(
                "SELECT mapping_sealed FROM conversations WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let Some(sealed) = sealed else {
            return Ok(());
        };
        let session = self.open_session(&place(MAPPING, id), &sealed)?;
        let mut query =
            db.prepare_cached("SELECT content_sealed FROM messages WHERE conversation_id = ?1")?;
        let rows = query.query_map([id], |r| r.get::<_, Vec<u8>>(0))?;
        let mut texts = Vec::new();
        for row in rows {
            texts.push(self.keys.open_text(&place(CONTENT, id), &row?)?);
        }
        for steps in self.read_steps(db, id)?.into_values().flatten() {
            texts.push(serde_json::to_string(&steps)?);
        }
        let pruned = self.seal_session(&place(MAPPING, id), &prune(session, &texts)?)?;
        db.execute(
            "UPDATE conversations SET mapping_sealed = ?2 WHERE id = ?1",
            (id, pruned),
        )?;
        Ok(())
    }

    /// Does it for every conversation of a project, whoever wrote it. Values
    /// still in the project get a new token with the next message.
    pub(super) fn prune_project(&self, db: &Transaction<'_>, project: i64) -> Result<()> {
        let mut query = db.prepare("SELECT id FROM conversations WHERE project_id = ?1")?;
        let ids: Vec<i64> = query
            .query_map([project], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.into_iter()
            .try_for_each(|id| self.prune_conversation(db, id))
    }

    /// Takes every conversation out of a project that is about to disappear.
    /// A shared one becomes private to its author, or to the owner of the
    /// project when the author could not read it any more.
    pub(super) fn detach(&self, db: &Transaction<'_>, project: i64) -> Result<()> {
        self.prune_project(db, project)?;
        for (id, author, owner) in shared_in(db, project)? {
            if self.right(db, &author, project)?.is_none() {
                self.give_conversation(db, id, &author, &owner)?;
            }
        }
        db.execute(
            "UPDATE conversations SET project_id = NULL, shared = 0 WHERE project_id = ?1",
            [project],
        )?;
        Ok(())
    }
}

/// Shared conversations of a project, with their author and its owner.
fn shared_in(db: &Transaction<'_>, project: i64) -> Result<Vec<(i64, String, String)>> {
    let mut query = db.prepare(
        "SELECT c.id, c.username, p.username FROM conversations c
         JOIN projects p ON p.id = c.project_id WHERE p.id = ?1 AND c.shared",
    )?;
    let rows = query.query_map([project], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::{DetectOptions, Detected, Escape, RestorePolicy, Span};

    #[test]
    fn only_the_values_that_messages_use_stay() {
        let mut session = Session::new();
        let mut mask = |text: &str| {
            let spans = vec![Span {
                start: 0,
                end: text.len(),
                entity: EntityType::new("PERSON").unwrap(),
                score: 1.0,
            }];
            let batch = [Detected { text, spans }];
            session
                .anonymize(&batch, &DetectOptions::default())
                .unwrap();
        };
        for name in ["Zoé Lebrun", "Max Morel", "Ada Petit"] {
            mask(name);
        }
        // Token 3 was altered by the model, and token 12 is not token 1.
        let texts = ["Hi <PERSON_2> and <person\\_3>, see <PERSON_12>".to_owned()];
        let mut session = prune(session, &texts).unwrap();
        let shown = session.restore(
            "<PERSON_1> <PERSON_2> <PERSON_3>",
            Escape::None,
            &RestorePolicy::everything(),
        );
        assert_eq!(shown.text, "<PERSON_1> Max Morel Ada Petit");
        assert!(!serde_json::to_string(&session).unwrap().contains("Lebrun"));
        // Its number is never given to somebody else.
        let spans = vec![Span {
            start: 0,
            end: 8,
            entity: EntityType::new("PERSON").unwrap(),
            score: 1.0,
        }];
        let batch = [Detected {
            text: "Luc Roux",
            spans,
        }];
        let masked = session
            .anonymize(&batch, &DetectOptions::default())
            .unwrap();
        assert_eq!(masked[0].text, "<PERSON_4>");
    }

    /// The day the core stores a session in another way, pruning must stop,
    /// not carry on with the part that it still understands.
    #[test]
    fn another_stored_form_is_an_error() {
        let known = serde_json::json!({
            "entries": [
                {"value": "Max Morel", "entity": "PERSON", "number": 1, "sweep": true}
            ],
            "reserved": []
        });
        let (pruned, kept) = prune_stored(known.clone(), &[]).unwrap();
        assert_eq!(kept, 0);
        assert!(!pruned.to_string().contains("Morel"));

        // Values kept in a place that this code does not know.
        let mut wider = known.clone();
        wider["spellings"] = serde_json::json!([{"value": "MAX MOREL", "of": 1}]);
        assert!(prune_stored(wider, &[]).is_err());
        // Another name for the list.
        let renamed = serde_json::json!({"values": known["entries"], "reserved": []});
        assert!(prune_stored(renamed, &[]).is_err());
        // A value without its number.
        let mut bare = known;
        bare["entries"][0].as_object_mut().unwrap().remove("number");
        assert!(prune_stored(bare, &[]).is_err());
    }
}
