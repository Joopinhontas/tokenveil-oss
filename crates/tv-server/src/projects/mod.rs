//! What a project adds before a conversation: its instructions, then its
//! knowledge, whole or as the extracts that match the question.
//!
//! The name and the description of the project are for people: they never
//! leave the server.

mod ahead;
mod passages;
mod prompt;
mod search;

use std::sync::Arc;

use serde::Serialize;
use tv_core::{Anonymized, DetectOptions, Session, SessionError, Span};

pub use self::ahead::Ahead;
use self::passages::{cut, located, replaced, Spanned};
pub use self::prompt::Layout;
use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use crate::store::{ProjectContent, Used, User};
use crate::veil::{joint_rules, rules, Findings, Rules, Said};

/// Part of the limit that extracts may fill: they change with each question,
/// so a provider cannot reuse them from one message to the next.
const EXTRACTS_SHARE: usize = 5;
/// Rounds after which masking must not change any more. Two are enough unless
/// values overlap across texts.
const MAX_ROUNDS: usize = 6;

/// Knowledge behind a reply, as shown to the user.
#[derive(Debug, Clone, Serialize)]
pub struct Knowledge {
    /// `whole` or `extracts`.
    pub mode: &'static str,
    pub items: Vec<KnowledgeItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeItem {
    pub id: i64,
    /// `None` once the item is deleted or out of reach.
    pub name: Option<String>,
    pub extracts: usize,
}

impl Knowledge {
    pub fn new(used: &Used, name: impl Fn(i64) -> Option<String>) -> Self {
        Self {
            mode: if used.whole { "whole" } else { "extracts" },
            items: used
                .items
                .iter()
                .map(|&(id, extracts)| KnowledgeItem {
                    id,
                    name: name(id),
                    extracts,
                })
                .collect(),
        }
    }
}

/// The texts of a project for one message, not masked yet.
pub struct Prepared {
    pub content: ProjectContent,
    pub layout: Layout,
    /// Items behind the reply. `None` without knowledge.
    pub used: Option<Used>,
    pub texts: Texts,
}

pub enum Texts {
    /// To analyse together with the message.
    Plain(Vec<Said>),
    /// Already analysed, because an extract says less than its document.
    Spanned(Vec<Spanned>, Arc<Rules>),
}

impl Prepared {
    pub fn knowledge(&self) -> Option<Knowledge> {
        let name = |id| {
            let item = self.content.items.iter().find(|item| item.0 == id);
            item.map(|item| item.1.clone())
        };
        self.used.as_ref().map(|used| Knowledge::new(used, name))
    }
}

impl ServerState {
    /// Reads and analyses the texts of a project for a question. Every text is
    /// analysed, also those that are not sent. The error names the one that
    /// cannot be. `joint`: others may read what is written with it.
    pub(crate) async fn prepare_project(
        &self,
        user: &User,
        project: i64,
        questions: Vec<String>,
        joint: bool,
    ) -> ApiResult<Prepared> {
        // The first message after a change analyses the whole project: one at a
        // time for each user, so that nobody can take every thread.
        let _place = self.preparing().place(&user.username).await;
        let username = user.username.clone();
        let (content, budget, mine, owners) = self
            .run(move |store| {
                let Some(content) = store.project_content(&username, project)? else {
                    return Ok(None);
                };
                let budget = store.project_rules()?.knowledge_tokens;
                let is_owner = content.owner.eq_ignore_ascii_case(&username);
                let terms = |person: &str| {
                    if joint || !is_owner {
                        joint_rules(store, &[person])
                    } else {
                        rules(store, person)
                    }
                };
                let owners = terms(&content.owner)?;
                let mine = if joint {
                    terms(&username)?
                } else {
                    rules(store, &username)?
                };
                Ok(Some((content, budget, mine, owners)))
            })
            .await?
            .ok_or_else(|| {
                ApiError::conflict(
                    "project_unavailable",
                    "The project of this conversation is not available to you any more. \
                     Move the conversation out of it to continue.",
                )
            })?;

        // Terms that only the owner declared protect the texts of the project
        // whoever sends them.
        let owners_terms = !mine.same_as(&owners);
        let whole = content.tokens <= budget;
        let spanned = owners_terms || !whole;
        let mut readers = vec![Arc::clone(&mine)];
        if owners_terms {
            readers.push(owners);
        }
        let mut said = Vec::new();
        let mut parts = Vec::new();
        if !content.instructions.is_empty() {
            let texts = vec![Said::alone(content.instructions.clone())];
            let part = self
                .analyse(&user.username, &readers, &texts, spanned)
                .await;
            said.extend(texts);
            parts.extend(part.map_err(|error| error.about("instructions"))?);
        }
        let layout_start = parts.len();
        for (id, name, text) in &content.items {
            let texts = item_texts(name, text);
            let part = self
                .analyse(&user.username, &readers, &texts, spanned)
                .await;
            said.extend(texts);
            parts.extend(part.map_err(|error| error.about(*id))?);
        }

        if whole {
            let items: Vec<(i64, usize)> = content.items.iter().map(|item| (item.0, 1)).collect();
            let texts = if spanned {
                Texts::Spanned(parts, mine)
            } else {
                Texts::Plain(said)
            };
            return Ok(Prepared {
                layout: Layout::new(layout_start > 0, items.iter().map(|item| item.1), true),
                used: (!items.is_empty()).then_some(Used { whole, items }),
                content,
                texts,
            });
        }
        let ids: Vec<i64> = content.items.iter().map(|item| item.0).collect();
        let room = budget / EXTRACTS_SHARE;
        let (texts, items) = tokio::task::spawn_blocking(move || {
            extracts(parts, layout_start, &ids, &questions, room)
        })
        .await
        .map_err(ApiError::internal)??;
        Ok(Prepared {
            layout: Layout::new(layout_start > 0, items.iter().map(|item| item.1), false),
            used: Some(Used { whole, items }),
            content,
            texts: Texts::Spanned(texts, mine),
        })
    }

    /// Looks for sensitive values in the texts of one item, with the terms of
    /// every reader. The ranges are only worked out when `spanned`.
    async fn analyse(
        &self,
        username: &str,
        readers: &[Arc<Rules>],
        texts: &[Said],
        spanned: bool,
    ) -> ApiResult<Vec<Spanned>> {
        let mut parts: Vec<Spanned> = texts
            .iter()
            .map(|said| Spanned::new(said.text.clone()))
            .collect();
        for reader in readers {
            for (part, said) in parts.iter_mut().zip(texts) {
                let said = vec![(said.clone(), Arc::clone(reader))];
                let findings = self.find_with(username, said).await?;
                if spanned {
                    let text = part.text.clone();
                    let spans = tokio::task::spawn_blocking(move || located(&findings, &text))
                        .await
                        .map_err(ApiError::internal)??;
                    part.spans.extend(spans);
                }
            }
        }
        Ok(parts)
    }
}

/// The name of an item tells what its text is about.
fn item_texts(name: &str, text: &str) -> Vec<Said> {
    vec![
        Said::alone(name.to_owned()),
        Said::after(name, text.to_owned()),
    ]
}

/// Texts to send, then the items they come from with the number of extracts.
type Extracts = (Vec<Spanned>, Vec<(i64, usize)>);

/// Keeps the instructions, then the name and the matching extracts of each
/// useful item, in the order of the project.
fn extracts(
    mut parts: Vec<Spanned>,
    start: usize,
    ids: &[i64],
    questions: &[String],
    room: usize,
) -> ApiResult<Extracts> {
    let documents = parts.split_off(start);
    let mut passages = Vec::new();
    for (index, document) in documents.chunks(2).enumerate() {
        if let [_, text] = document {
            passages.extend(cut(text).into_iter().map(|passage| (index, passage)));
        }
    }
    let entries = passages.iter().filter_map(|(index, passage)| {
        let name = documents.get(index * 2)?;
        Some((name.text.as_str(), passage.text.as_str()))
    });
    let found = search::best(entries, questions, room).map_err(|error| {
        // The cause could quote the question.
        tracing::error!(code = ?error.sqlite_error_code(), "the knowledge search failed");
        ApiError::unavailable(
            "knowledge_search_failed",
            "The knowledge of the project could not be searched. Nothing was sent.",
        )
    })?;

    let mut texts = parts;
    let mut used: Vec<(i64, usize)> = Vec::new();
    let mut last = None;
    for (position, (index, passage)) in passages.into_iter().enumerate() {
        if !found.contains(&position) {
            continue;
        }
        let (Some(&id), Some(name)) = (ids.get(index), documents.get(index * 2)) else {
            continue;
        };
        if last != Some(index) {
            last = Some(index);
            texts.push(name.clone());
            used.push((id, 0));
        }
        texts.push(passage);
        if let Some(item) = used.last_mut() {
            item.1 += 1;
        }
    }
    Ok((texts, used))
}

/// Masks the texts of a project together with those of the conversation. A
/// value found in one is masked in the others, so this goes on until nothing
/// changes. The project comes first, which fixes the numbers of its tokens.
pub fn mask_together(
    session: &mut Session,
    project: &[Spanned],
    options: &DetectOptions,
    others: &Findings,
) -> Result<(Vec<Anonymized>, Vec<Anonymized>), SessionError> {
    let mut project = project.to_vec();
    for _ in 0..MAX_ROUNDS {
        let masked = settle(session, &project, options, others)?;
        if !cover_edges(session, &mut project, options)? {
            return Ok(masked);
        }
    }
    Err(SessionError::Sweep)
}

fn settle(
    session: &mut Session,
    project: &[Spanned],
    options: &DetectOptions,
    others: &Findings,
) -> Result<(Vec<Anonymized>, Vec<Anonymized>), SessionError> {
    let batch: Vec<_> = project.iter().map(Spanned::detected).collect();
    let mut last = None;
    for _ in 0..MAX_ROUNDS {
        let masked = (session.anonymize(&batch, options)?, others.mask(session)?);
        if last.as_ref() == Some(&masked) {
            return Ok(masked);
        }
        last = Some(masked);
    }
    Err(SessionError::Sweep)
}

/// A value that the session knows may lie across the edge of an extract,
/// where no search of the extract alone finds it. Each extract is masked
/// between its neighbours, on a copy of the session, and what crosses an edge
/// becomes a range of the extract. Returns whether a range was added.
fn cover_edges(
    session: &Session,
    project: &mut [Spanned],
    options: &DetectOptions,
) -> Result<bool, SessionError> {
    let placed: Vec<_> = project.iter().map(Spanned::in_place).collect();
    let wider: Vec<_> = placed.iter().flatten().collect();
    if wider.is_empty() {
        return Ok(false);
    }
    let batch: Vec<_> = wider.iter().map(|(text, _, _)| text.detected()).collect();
    let mut trial = session.clone();
    let masked = trial.anonymize(&batch, options)?;
    let mut masked = masked.iter();
    let mut added = false;
    for (part, placed) in project.iter_mut().zip(&placed) {
        let Some((wider, start, end)) = placed else {
            continue;
        };
        let masked = masked.next().ok_or(SessionError::InvalidSpan)?;
        let found = replaced(&trial, &masked.text, &wider.text).ok_or(SessionError::InvalidSpan)?;
        for span in found {
            let crosses = |edge: usize| span.start < edge && edge < span.end;
            if !crosses(*start) && !crosses(*end) {
                continue;
            }
            let piece = Span {
                start: span.start.max(*start) - start,
                end: span.end.min(*end) - start,
                // Masked here and not searched for elsewhere: it is only a
                // piece of a value.
                score: Span::SWEEP_MIN_SCORE / 2.0,
                entity: span.entity,
            };
            let known = |other: &Span| other.start <= piece.start && piece.end <= other.end;
            if piece.start < piece.end && !part.spans.iter().any(known) {
                part.spans.push(piece);
                added = true;
            }
        }
    }
    Ok(added)
}
