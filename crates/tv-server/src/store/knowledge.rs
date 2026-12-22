//! Texts that a project gives to every conversation in it.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::projects::{allowed, touch, Allowed, INSTRUCTIONS};
use super::{now, place, ProjectRefusal, Result, Right, Store};

const NAME: &str = "project_items.name_sealed";
const CONTENT: &str = "project_items.content_sealed";
const MAX_ITEMS: i64 = 200;
/// Text of a whole project. All of it is searched for sensitive values.
const MAX_TOTAL_BYTES: i64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub size: i64,
    pub tokens: i64,
    pub created_by: String,
    pub created_at: f64,
}

pub struct NewItem {
    /// `text` or `file`.
    pub kind: &'static str,
    pub name: String,
    pub content: String,
    /// Bytes of the original.
    pub size: usize,
}

/// Everything a conversation of the project needs.
pub struct ProjectContent {
    pub id: i64,
    pub revision: i64,
    pub owner: String,
    pub instructions: String,
    /// Identifier, name and text, in a fixed order.
    pub items: Vec<(i64, String, String)>,
    pub tokens: usize,
}

/// Items that a reply could read, with the number of extracts of each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    /// The items were sent whole.
    pub whole: bool,
    pub items: Vec<(i64, usize)>,
}

/// Rough size for a model, on the high side for European languages.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(3)
}

const COLUMNS: &str = "id, kind, size, tokens, created_by, created_at, name_sealed";

impl Store {
    fn open_item(&self, row: &Row<'_>) -> Result<Item> {
        let id = row.get(0)?;
        let name: Vec<u8> = row.get(6)?;
        Ok(Item {
            id,
            kind: row.get(1)?,
            name: self.keys.open_text(&place(NAME, id), &name)?,
            size: row.get(2)?,
            tokens: row.get(3)?,
            created_by: row.get(4)?,
            created_at: row.get(5)?,
        })
    }

    pub fn items(&self, username: &str, project: i64) -> Result<Allowed<Vec<Item>>> {
        self.read(|db| {
            allowed!(self.require(db, username, project, Right::Use));
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS} FROM project_items WHERE project_id = ?1 ORDER BY id"
            ))?;
            let mut rows = query.query([project])?;
            let mut items = Vec::new();
            while let Some(row) = rows.next()? {
                items.push(self.open_item(row)?);
            }
            Ok(Ok(items))
        })
    }

    /// An item with its text.
    pub fn item(&self, username: &str, project: i64, id: i64) -> Result<Allowed<(Item, String)>> {
        self.read(|db| {
            allowed!(self.require(db, username, project, Right::Use));
            let mut query = db.prepare(&format!(
                "SELECT {COLUMNS}, content_sealed FROM project_items
                 WHERE project_id = ?1 AND id = ?2"
            ))?;
            let mut rows = query.query((project, id))?;
            let Some(row) = rows.next()? else {
                return Ok(Err(ProjectRefusal::Unknown));
            };
            let sealed: Vec<u8> = row.get(7)?;
            let content = self.keys.open_text(&place(CONTENT, id), &sealed)?;
            Ok(Ok((self.open_item(row)?, content)))
        })
    }

    /// Asked before a file is received. [`Self::add_item`] checks again.
    pub fn may_edit_project(&self, username: &str, project: i64) -> Result<Allowed<()>> {
        self.read(|db| self.require(db, username, project, Right::Edit))
    }

    pub fn add_item(&self, username: &str, project: i64, item: &NewItem) -> Result<Allowed<Item>> {
        let tokens = estimate_tokens(&item.content);
        self.change(|db| {
            allowed!(self.require(db, username, project, Right::Edit));
            let (count, total): (i64, i64) = db.query_row(
                "SELECT count(*), coalesce(sum(length(content_sealed)), 0)
                 FROM project_items WHERE project_id = ?1",
                [project],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if count >= MAX_ITEMS || total + item.content.len() as i64 > MAX_TOTAL_BYTES {
                return Ok(Err(ProjectRefusal::Full));
            }
            let created_at = now();
            db.execute(
                "INSERT INTO project_items (project_id, kind, name_sealed, content_sealed, size,
                     tokens, created_by, created_at)
                 VALUES (?1, ?2, x'', x'', ?3, ?4, ?5, ?6)",
                (
                    project,
                    item.kind,
                    item.size as i64,
                    tokens as i64,
                    username,
                    created_at,
                ),
            )?;
            let id = db.last_insert_rowid();
            let seal = |column, text: &str| self.keys.seal(&place(column, id), text.as_bytes());
            db.execute(
                "UPDATE project_items SET name_sealed = ?2, content_sealed = ?3 WHERE id = ?1",
                (id, seal(NAME, &item.name)?, seal(CONTENT, &item.content)?),
            )?;
            touch(db, project, true)?;
            Ok(Ok(Item {
                id,
                kind: item.kind.into(),
                name: item.name.clone(),
                size: item.size as i64,
                tokens: tokens as i64,
                created_by: username.into(),
                created_at,
            }))
        })
    }

    /// Replaces the name or the text of an item, which keeps its number.
    pub fn change_item(
        &self,
        username: &str,
        project: i64,
        id: i64,
        name: Option<&str>,
        content: Option<&str>,
    ) -> Result<Allowed<Item>> {
        let done = self.change(|db| {
            allowed!(self.require(db, username, project, Right::Edit));
            let others: Option<i64> = db
                .query_row(
                    "SELECT (SELECT coalesce(sum(length(o.content_sealed)), 0) FROM project_items o
                         WHERE o.project_id = i.project_id AND o.id <> i.id)
                     FROM project_items i WHERE i.project_id = ?1 AND i.id = ?2",
                    (project, id),
                    |r| r.get(0),
                )
                .optional()?;
            let Some(others) = others else {
                return Ok(Err(ProjectRefusal::Unknown));
            };
            let size = content.map(|text| text.len() as i64);
            if size.is_some_and(|size| others + size > MAX_TOTAL_BYTES) {
                return Ok(Err(ProjectRefusal::Full));
            }
            let seal = |column, text: Option<&str>| {
                text.map(|text| self.keys.seal(&place(column, id), text.as_bytes()))
                    .transpose()
            };
            db.execute(
                "UPDATE project_items SET name_sealed = coalesce(?2, name_sealed),
                     content_sealed = coalesce(?3, content_sealed),
                     size = coalesce(?4, size), tokens = coalesce(?5, tokens)
                 WHERE id = ?1",
                (
                    id,
                    seal(NAME, name)?,
                    seal(CONTENT, content)?,
                    size,
                    content.map(|text| estimate_tokens(text) as i64),
                ),
            )?;
            // The old text is gone: so are its values.
            self.prune_project(db, project)?;
            touch(db, project, true)?;
            let row = format!("SELECT {COLUMNS} FROM project_items WHERE id = ?1");
            let mut query = db.prepare(&row)?;
            let mut rows = query.query([id])?;
            Ok(match rows.next()? {
                Some(row) => Ok(self.open_item(row)?),
                None => Err(ProjectRefusal::Unknown),
            })
        })?;
        if done.is_ok() {
            self.forget_deleted()?;
        }
        Ok(done)
    }

    /// Takes its values out of the conversations of the project too.
    pub fn delete_item(&self, username: &str, project: i64, id: i64) -> Result<Allowed<()>> {
        let done = self.change(|db| {
            allowed!(self.require(db, username, project, Right::Edit));
            let deleted = db.execute(
                "DELETE FROM project_items WHERE project_id = ?1 AND id = ?2",
                (project, id),
            )?;
            if deleted == 0 {
                return Ok(Err(ProjectRefusal::Unknown));
            }
            self.prune_project(db, project)?;
            touch(db, project, true)?;
            Ok(Ok(()))
        })?;
        if done.is_ok() {
            self.forget_deleted()?;
        }
        Ok(done)
    }

    /// `None` when the user may not use the project, or not any more.
    pub fn project_content(&self, username: &str, id: i64) -> Result<Option<ProjectContent>> {
        self.read(|db| {
            if self.right(db, username, id)?.is_none() {
                return Ok(None);
            }
            let (revision, owner, sealed): (i64, String, Vec<u8>) = db.query_row(
                "SELECT revision, username, instructions_sealed FROM projects WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let mut content = ProjectContent {
                id,
                revision,
                owner,
                instructions: self.keys.open_text(&place(INSTRUCTIONS, id), &sealed)?,
                items: Vec::new(),
                tokens: 0,
            };
            let mut query = db.prepare(
                "SELECT id, name_sealed, content_sealed FROM project_items
                 WHERE project_id = ?1 ORDER BY id",
            )?;
            let mut rows = query.query([id])?;
            while let Some(row) = rows.next()? {
                let item: i64 = row.get(0)?;
                let (name, text): (Vec<u8>, Vec<u8>) = (row.get(1)?, row.get(2)?);
                let name = self.keys.open_text(&place(NAME, item), &name)?;
                let text = self.keys.open_text(&place(CONTENT, item), &text)?;
                content.tokens += estimate_tokens(&text);
                content.items.push((item, name, text));
            }
            Ok(Some(content))
        })
    }

    /// Names of the items that the user may still see.
    pub fn item_names(&self, username: &str, ids: &[i64]) -> Result<BTreeMap<i64, String>> {
        self.read(|db| {
            let mut query = db.prepare_cached(
                "SELECT project_id, name_sealed FROM project_items WHERE id = ?1",
            )?;
            let mut rights = BTreeMap::new();
            let mut names = BTreeMap::new();
            for id in ids {
                let row: Option<(i64, Vec<u8>)> = query
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                let Some((project, sealed)) = row else {
                    continue;
                };
                if let std::collections::btree_map::Entry::Vacant(entry) = rights.entry(project) {
                    entry.insert(self.right(db, username, project)?.is_some());
                }
                if rights.get(&project) == Some(&true) {
                    names.insert(*id, self.keys.open_text(&place(NAME, *id), &sealed)?);
                }
            }
            Ok(names)
        })
    }
}
