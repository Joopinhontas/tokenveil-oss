//! A message before it leaves: what is analysed with it, and how it is masked.
//!
//! Sending and previewing share this path, so that a preview shows the bytes
//! that would be sent.

use std::collections::BTreeMap;
use std::sync::Arc;

use tv_core::{EntityType, Session, SessionError};

use crate::chat::shown;
use crate::error::ApiResult;
use crate::memory::{for_model, rules_of};
use crate::projects::{mask_together, Knowledge, Prepared, Texts};
use crate::state::ServerState;
use crate::store::{Line, Message, Used, User};
use crate::veil::{joint_rules, rules, Findings, Rules, Said};

/// The conversation that a message goes to.
#[derive(Debug, Clone, Copy, Default)]
pub struct Place {
    pub project: Option<i64>,
    /// Several people read it or wrote in it: the model is told who speaks.
    pub joint: bool,
}

/// A message with everything that is masked together with it, analysed.
pub struct Draft {
    pub project: Option<Prepared>,
    /// Who wrote in the conversation, the author of this message last. Empty
    /// when only one person speaks.
    speakers: Vec<String>,
    /// Lines of the memory of the one who writes. `None` where it is not
    /// used.
    pub memory: Option<Vec<Line>>,
    findings: Findings,
    /// The message, when the user sends it in clear.
    in_clear: Option<String>,
}

/// A question as it will be sent.
pub struct Masked {
    pub question: String,
    pub counts: BTreeMap<EntityType, usize>,
    pub project: Option<String>,
    pub used: Option<Used>,
    pub knowledge: Option<Knowledge>,
    /// The memory of its author as the model reads it, and its number of
    /// lines.
    pub memory: Option<(String, usize)>,
    /// Earlier messages that were in clear, masked too. `None` when this one
    /// is sent in clear, and they with it.
    pub past: Option<Vec<String>>,
    /// Each speaker with their token. Always masked, also in a message that is
    /// sent in clear: their name is not what its author chose to send.
    pub speakers: Vec<(String, String)>,
    /// Owner of the project.
    pub owner: Option<String>,
}

impl Masked {
    /// Token of the author of this message, when the model is told.
    pub fn author(&self) -> Option<&str> {
        self.speakers.last().map(|(_, token)| token.as_str())
    }
}

/// Distinct authors of the messages in the order they came, then `last`.
fn speakers(history: &[Message], last: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for message in history.iter().filter(|message| message.from_user) {
        let known = |name: &String| name.eq_ignore_ascii_case(&message.author);
        if !known(&last.to_owned()) && !names.iter().any(known) {
            names.push(message.author.clone());
        }
    }
    names.push(last.to_owned());
    names
}

impl ServerState {
    /// Analyses the texts of the project, then the memory of the user, then
    /// the names of those who speak, then what was exchanged in clear, then the
    /// message. The order gives the same tokens to the same project in every
    /// conversation. A message sent in clear stays as it is, and so does what
    /// comes before it. The project, the memory and the names are always
    /// masked. The error names the line of the memory that cannot be.
    ///
    /// In a conversation of several people, each text is searched for the
    /// terms of the organisation, of the owner of the project and of its own
    /// author.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn draft(
        &self,
        user: &User,
        place: Place,
        memory: Option<Vec<Line>>,
        history: &[Message],
        session: &Session,
        content: String,
        anonymize: bool,
    ) -> ApiResult<Draft> {
        let mut project = match place.project {
            Some(project) => {
                let questions = search_texts(&content, history, session);
                let prepared = self.prepare_project(user, project, questions, place.joint);
                Some(prepared.await?)
            }
            None => None,
        };
        let names = if place.joint {
            speakers(history, &user.username)
        } else {
            Vec::new()
        };
        let mut said = match project.as_mut().map(|project| &mut project.texts) {
            Some(Texts::Plain(texts)) => std::mem::take(texts),
            _ => Vec::new(),
        };
        let lines = memory.as_deref().unwrap_or_default();
        let (lines, rules_of_lines) = self.read_memory(user, lines).await?;
        let memory_start = said.len();
        said.extend(lines);
        let names_start = said.len();
        said.extend(names.iter().cloned().map(Said::name));
        let ours = said.len();
        // Who wrote each of the texts that follow.
        let mut authors = Vec::new();
        let mut in_clear = None;
        if anonymize {
            let past: Vec<(bool, String)> = history
                .iter()
                .map(|message| (message.from_user, shown(message, session)))
                .collect();
            for (index, message) in history.iter().enumerate() {
                if message.clear {
                    let text = past[index].1.clone();
                    said.push(Said::next(&past[..index], message.from_user, text));
                    authors.push(message.author.clone());
                }
            }
            said.push(Said::next(&past, true, content));
            authors.push(user.username.clone());
        } else {
            in_clear = Some(content);
        }
        let owner = project
            .as_ref()
            .map(|project| project.content.owner.clone());
        let terms = self.terms_of(user, place, owner, authors).await?;
        let said = said.into_iter().enumerate().map(|(index, said)| {
            if (memory_start..names_start).contains(&index) {
                return (said, Arc::clone(&rules_of_lines));
            }
            let author = index.checked_sub(ours).map_or(0, |at| at + 1);
            (said, Arc::clone(&terms[author]))
        });
        Ok(Draft {
            project,
            speakers: names,
            memory,
            findings: self.find_with(&user.username, said.collect()).await?,
            in_clear,
        })
    }

    /// Analyses each line of a memory alone, so that the error names it.
    async fn read_memory(&self, user: &User, lines: &[Line]) -> ApiResult<(Vec<Said>, Arc<Rules>)> {
        let username = user.username.clone();
        let common = self.run(move |store| rules(store, &username)).await?;
        let rules = rules_of(lines.iter().map(|line| &line.said), &common);
        let mut read = Vec::with_capacity(lines.len());
        for line in lines {
            let said = Said::alone(line.said.text.clone());
            self.find_with(&user.username, vec![(said.clone(), Arc::clone(&rules))])
                .await
                .map_err(|error| error.about_line(line.id))?;
            read.push(said);
        }
        Ok((read, rules))
    }

    /// What to search the project for, then the text of each author.
    pub(crate) async fn terms_of(
        &self,
        user: &User,
        place: Place,
        owner: Option<String>,
        authors: Vec<String>,
    ) -> ApiResult<Vec<Arc<Rules>>> {
        let username = user.username.clone();
        self.run(move |store| {
            if !place.joint {
                let options = rules(store, &username)?;
                return Ok(vec![options; authors.len() + 1]);
            }
            let mut known: BTreeMap<String, Arc<Rules>> = BTreeMap::new();
            let mut terms = Vec::with_capacity(authors.len() + 1);
            for author in std::iter::once(username).chain(authors) {
                // As the database compares names: only A to Z ignore the case.
                let author = author.to_ascii_lowercase();
                let options = match known.get(&author) {
                    Some(options) => Arc::clone(options),
                    None => {
                        let people: Vec<&str> = owner
                            .as_deref()
                            .into_iter()
                            .chain([author.as_str()])
                            .collect();
                        let options = joint_rules(store, &people)?;
                        known.insert(author, Arc::clone(&options));
                        options
                    }
                };
                terms.push(options);
            }
            Ok(terms)
        })
        .await
    }
}

impl Draft {
    /// Masks everything at once with the mapping of the conversation.
    pub fn mask(&self, session: &mut Session) -> Result<Masked, SessionError> {
        let project = self.project.as_ref();
        let mut texts: Vec<String> = Vec::new();
        let mut masked = match project.map(|project| &project.texts) {
            Some(Texts::Spanned(parts, rules)) => {
                let (first, masked) =
                    mask_together(session, parts, &rules.options, &self.findings)?;
                texts.extend(first.into_iter().map(|m| m.text));
                masked
            }
            _ => self.findings.mask(session)?,
        };
        let (question, counts) = match &self.in_clear {
            Some(content) => (content.clone(), BTreeMap::new()),
            None => {
                let question = masked.pop().ok_or(SessionError::InvalidSpan)?;
                (question.text, question.counts)
            }
        };
        texts.extend(masked.into_iter().map(|m| m.text));
        let expected = project.map_or(0, |project| project.layout.len());
        if texts.len() < expected {
            return Err(SessionError::InvalidSpan);
        }
        let mut memory = texts.split_off(expected);
        let lines = self.memory.as_ref().map_or(0, Vec::len);
        if memory.len() < lines {
            return Err(SessionError::InvalidSpan);
        }
        let mut tokens = memory.split_off(lines);
        if tokens.len() < self.speakers.len() {
            return Err(SessionError::InvalidSpan);
        }
        let past = tokens.split_off(self.speakers.len());
        let past = self.in_clear.is_none().then_some(past);
        let speakers: Vec<(String, String)> = self.speakers.iter().cloned().zip(tokens).collect();
        if speakers.iter().any(|(name, token)| token == name) {
            // A name never leaves, whatever happened before.
            return Err(SessionError::InvalidSpan);
        }
        Ok(Masked {
            question,
            counts,
            project: project
                .map(|project| project.layout.assemble(texts))
                .filter(|text| !text.is_empty()),
            used: project.and_then(|project| project.used.clone()),
            knowledge: project.and_then(Prepared::knowledge),
            memory: self.memory.as_ref().map(|_| (for_model(&memory), lines)),
            past,
            speakers,
            owner: project.map(|project| project.content.owner.clone()),
        })
    }
}

/// What to look for in the knowledge of a project: the question, and the one
/// before it, which a short question such as "and the second one?" goes on.
fn search_texts(question: &str, history: &[Message], session: &Session) -> Vec<String> {
    let before = history.iter().rev().find(|message| message.from_user);
    let before = before.map(|message| shown(message, session));
    std::iter::once(question.to_owned()).chain(before).collect()
}
