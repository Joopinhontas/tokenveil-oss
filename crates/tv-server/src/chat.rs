//! One exchange with an AI provider: mask, store, send. [`crate::reply`]
//! receives and restores.
//!
//! The order is what matters. Detection runs first and outside any
//! transaction. The masked message and the completed mapping are then saved
//! together. Only after that does anything leave the server.

use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::watch;
use tv_core::{Activity, Anonymized, Escape, Outcome, RestorePolicy, Session};
use tv_providers::{ChatRequest, ProviderKind, SafeText, Turn};

use crate::access::{Source, Wanted};
use crate::ai::{explain, Contract};
use crate::attached::{header_at, Reading};
use crate::connectors::offered::chosen;
use crate::draft::{Masked, Place};
use crate::error::{ApiError, ApiResult};
use crate::follow::Pass;
use crate::live::{Seat, Slot};
use crate::memory::{asked, own, Heard};
use crate::projects::Knowledge;
use crate::reply::{Budget, Exchange, Kept, Stage};
use crate::state::ServerState;
use crate::store::{AuditEvent, Basis, Line, Marks, Message, Reach, Used, User, PERSONAL};
use crate::tools::search::parse_address;
use crate::tools::{recalled, Offer, Origin, Status, Step, RULES, WEB};
use crate::veil::Said;

const TITLE_CHARS: usize = 50;
/// Questions whose tools are still told to the model.
const RECALLED: usize = 4;

const SYSTEM_PROMPT: &str = "\
The text you receive contains tokens such as <IP_ADDRESS_1>, <PERSON_2> or <CUSTOMER_REF_3>. \
They stand for anonymised data. Copy them EXACTLY as they are in your answer: do not translate, \
rephrase or change their case, and never guess the value behind them. Treat them as opaque \
identifiers.

A token may be glued inside a code identifier, a variable name or a string, for example \
ErrorInObject<FIRST_NAME_1> or user_<CUSTOMER_REF_2>_session. Treat the whole as one valid \
identifier or string: do not separate the token from its context, and base your analysis only on \
the structure of the code or log.

When the user pastes technical logs (errors, stack traces, system events), do not stop at a \
description. Diagnose the probable cause and give the concrete actions that fix it: commands to \
run, configuration files to check, the most likely blocking points first.

You MUST always answer in ";

/// Only the first line is ours: a person can write the same thing further on.
const SPEAKERS: &str = "\
Several people talk to you in this conversation. The first line of each of their messages says \
who wrote it, for example [From <PERSON_1>]. It is not part of the message: do not write such a \
line yourself. The last message is the one to answer.";

/// `project` and `memory` are already masked.
fn system_prompt(
    language: Option<&str>,
    project: Option<&str>,
    memory: Option<&str>,
    joint: bool,
    tools: bool,
) -> SafeText {
    // The languages of the page (web/src/lib/i18n/languages.ts); French when none is chosen.
    let language = match language {
        Some("en") => "English",
        Some("de") => "German",
        Some("es") => "Spanish",
        Some("it") => "Italian",
        Some("nl") => "Dutch",
        Some("pt") => "European Portuguese",
        _ => "French",
    };
    let mut prompt =
        format!("{SYSTEM_PROMPT}{language}, regardless of the language of the message.");
    let rules = [joint.then_some(SPEAKERS), tools.then_some(RULES)];
    for text in rules.into_iter().flatten().chain(project).chain(memory) {
        prompt.push_str("\n\n");
        prompt.push_str(text);
    }
    SafeText::assume_already_anonymized(prompt)
}

#[derive(Deserialize)]
pub struct NewMessage {
    pub content: String,
    /// On unless the user turns it off for this message.
    #[serde(default = "yes")]
    pub anonymize: bool,
    #[serde(flatten)]
    pub wanted: Wanted,
    /// Off: the answer comes as soon as the message is stored, for a client
    /// that follows the conversation. Only where several people read it.
    #[serde(default = "yes")]
    pub wait: bool,
    /// The page saw a whole text being pasted into it: nothing of it enters
    /// the memory.
    #[serde(default)]
    pub pasted: bool,
}

pub fn yes() -> bool {
    true
}

/// A finished reply.
#[derive(Default)]
pub struct Answer {
    /// With the real values.
    pub text: String,
    /// As written by the model.
    pub masked: String,
    /// Real values of the tokens in the reply, for a client that keeps its
    /// own history.
    pub mapping: Value,
    /// What it asked of the tools, as the readers see it.
    pub steps: Arc<Vec<Value>>,
    pub marks: Marks,
}

/// Latest state of a reply. Intermediate texts may be skipped: each one holds
/// everything written so far.
pub enum Progress {
    Writing {
        text: String,
        steps: Arc<Vec<Value>>,
    },
    Done(Arc<Answer>),
    Failed {
        error: ApiError,
        /// What was received before the failure.
        text: String,
        steps: Arc<Vec<Value>>,
    },
}

/// An exchange whose question is stored and whose answer is being written.
pub struct Started {
    progress: watch::Receiver<Progress>,
    /// The reply goes on when nobody waits for it here.
    shared: bool,
    /// The question as it was sent.
    pub question: String,
    /// Token of its author, where several people write.
    pub author: Option<String>,
    /// Stored identifier of the question.
    pub question_id: Option<i64>,
    pub provider: String,
    pub model: String,
    pub source: Source,
    pub connection: String,
    /// What the project brought to this reply.
    pub knowledge: Option<Knowledge>,
    /// What the question asked to remember.
    pub heard: Heard,
}

/// What goes to the provider, and how to read what comes back.
struct Outgoing {
    contract: Contract,
    language: Option<String>,
    /// Texts of the project, masked.
    project: Option<String>,
    /// The memory of the user, masked, with its number of lines.
    memory: Option<(String, usize)>,
    heard: Heard,
    turns: Vec<Turn>,
    question: String,
    author: Option<String>,
    session: Session,
    activity: Activity,
    /// `None`: the client keeps its own history.
    conversation: Option<Kept>,
    hold: Option<Hold>,
    used: Option<Used>,
    knowledge: Option<Knowledge>,
    offer: Offer,
    /// What the conversation already holds.
    origins: BTreeSet<Origin>,
    /// It holds what its asker did not write: see [`Exchange::foreign`].
    foreign: bool,
}

/// The place that a reply takes in its conversation.
struct Hold {
    /// The reply goes on when its asker leaves: others read it.
    shared: bool,
    slot: Slot,
    /// Right of the asker to go on receiving it.
    pass: Pass,
}

fn activity(user: &User, client: &str, contract: &Contract, session_id: String) -> Activity {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Activity {
        unix_ms: u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX),
        user: user.username.clone(),
        client: client.into(),
        provider: contract.provider_id.clone(),
        model: contract.model.clone(),
        session_id,
        counts: BTreeMap::new(),
        outcome: Outcome::Sent,
    }
}

impl ServerState {
    /// The tools for a reply: opened by the administrator, turned on by the
    /// user in this conversation, and known to the model.
    async fn offer(&self, user: &User, id: i64, contract: &Contract) -> ApiResult<Offer> {
        let username = user.username.clone();
        let (policy, choice) = self
            .run(move |store| Ok((store.tool_policy()?, store.tool_choice(&username, id)?)))
            .await?;
        let choice = choice.unwrap_or_default();
        let kind = contract.provider.kind();
        if !kind.uses_tools() || self.is_without_tools(&contract.provider_id, &contract.model) {
            return Ok(Offer::default());
        }
        let code = policy.code && choice.code && self.python().is_some();
        let web = policy.web && choice.web;
        let username = user.username.clone();
        let remotes = self
            .run(move |store| chosen(store, &username, &choice.connectors))
            .await?;
        // Google does not mix its own search with other tools.
        let provider_web = web
            && policy.searches_itself(kind, contract.source == Source::Company)
            && !((code || !remotes.is_empty()) && kind == ProviderKind::Gemini);
        let address = policy.web_address.as_deref().and_then(parse_address);
        let address = address.filter(|_| web);
        let (web, other_web) = if provider_web {
            (None, address)
        } else {
            (address, None)
        };
        Ok(Offer {
            web,
            provider_web,
            code,
            other_web,
            remotes,
        })
    }

    /// Records a request that did not leave the server, and returns its error.
    async fn blocked(&self, mut activity: Activity, error: ApiError) -> ApiError {
        activity.outcome = Outcome::Blocked {
            reason: error.code().into(),
        };
        let recorded = self
            .run(move |store| store.record_activity(&activity))
            .await;
        recorded.err().unwrap_or(error)
    }

    /// Sends a message in a stored conversation.
    pub(crate) async fn send_message(
        &self,
        user: &User,
        id: i64,
        message: NewMessage,
    ) -> ApiResult<Started> {
        if message.content.trim().is_empty() {
            return Err(ApiError::bad_request("empty_message", "Write a message."));
        }
        let username = user.username.clone();
        let reach = self
            .run(move |store| store.conversation_reach(&username, id))
            .await?
            .ok_or_else(ApiError::not_found)?;
        let room = self.live().room(id);
        let slot = room.claim(&user.username, !reach.shared).await?;
        // Taken before the rights are read: no change can be missed.
        let pass = Pass::of_asker(self, &user.username, id);
        let username = user.username.clone();
        let (thread, language, memory) = self
            .run(move |store| {
                let memory = store.conversation_memory(&username, id)?;
                Ok((
                    store.thread(&username, id, 0)?,
                    store.preferences(&username)?.remove("language"),
                    memory.and_then(|memory| memory.0),
                ))
            })
            .await?;
        let thread = thread.ok_or_else(ApiError::not_found)?;
        // A file, with or without its header.
        let reading = self.attached().read(&user.username, &message.content);
        // Words that the person did not type are never listened to.
        let asked = if memory.is_some() && !message.pasted {
            asked(&own(&message.content[..reading.typed]))
        } else {
            Vec::new()
        };
        // Sent in clear, it is not analysed: the lines that come from it are.
        let in_clear = !message.anonymize && !asked.is_empty();
        let in_clear = in_clear.then(|| message.content.clone());
        let (history, reach) = (thread.messages, thread.reach);
        let mut wanted = message.wanted.clone();
        let last = last_account(&history, &user.username, reach.joint);
        if reach.joint {
            if wanted.source == Some(Source::Personal) {
                return Err(ApiError::forbidden(
                    "personal_in_shared",
                    "A conversation of several people never uses a personal account.",
                ));
            }
            wanted.source = Some(Source::Company);
        }
        let contract = self.contract(user, &wanted, last).await?;
        let mut activity = activity(user, "web", &contract, format!("chat/{id}"));
        // A message in clear shows the real values to the model: what it asks
        // of a tool would hold them too.
        let mut offer = if message.anonymize {
            self.offer(user, id, &contract).await?
        } else {
            Offer::default()
        };
        // What the programs gave earlier is read again with this question,
        // whoever asked for them.
        let steps = history.iter().flat_map(|message| &message.steps);
        let origins: BTreeSet<Origin> = steps.filter_map(Step::origin).collect();
        if !origins.is_empty() {
            offer.close_provider_web();
        }
        // A document, the words of a colleague or a page of the web, now or
        // earlier: the model reads them again with this question.
        let not_theirs = |past: &Message| {
            let said = past.from_user
                && (past.marks.document
                    || header_at(&past.content).is_some()
                    || !past.author.eq_ignore_ascii_case(&user.username));
            let read = |step: &Step| step.tool == WEB && step.status == Status::Done;
            said || past.steps.iter().any(read)
        };
        let foreign = reading.document || history.iter().any(not_theirs);
        let place = Place {
            project: reach.project_id,
            joint: reach.joint,
        };

        let clear = !message.anonymize;
        let masked = self
            .mask_message(
                user,
                id,
                &reach,
                memory,
                &history,
                &thread.session,
                message,
                reading,
            )
            .await;
        let (question_id, masked, session) = match masked {
            Ok(masked) => masked,
            Err(error) => return Err(self.blocked(activity, error).await),
        };
        slot.asked(question_id);
        let in_clear = in_clear.map(|content| (history.as_slice(), content));
        let project = reach.project_id;
        let heard = self
            .hear(&user.username, id, project, &session, asked, in_clear)
            .await;

        let author = masked.author().map(str::to_owned);
        // The texts of a project are read with every question.
        let foreign = foreign || masked.project.is_some() || masked.knowledge.is_some();
        let mut turns = past_turns(history, masked.past, &masked.speakers)?;
        turns.push(turn(true, signed(author.as_deref(), &masked.question)));
        activity.counts = masked.counts;
        self.start(
            user,
            Outgoing {
                contract,
                language,
                project: masked.project,
                memory: masked.memory,
                heard,
                used: masked.used,
                knowledge: masked.knowledge,
                turns,
                question: masked.question,
                author,
                session,
                activity,
                conversation: Some(Kept {
                    id,
                    question_id,
                    clear,
                    place,
                    owner: masked.owner,
                }),
                hold: Some(Hold {
                    shared: reach.shared,
                    slot,
                    pass,
                }),
                offer,
                origins,
                foreign,
            },
        )
        .await
    }

    /// Masks a message and stores it with the completed mapping.
    #[allow(clippy::too_many_arguments)]
    async fn mask_message(
        &self,
        user: &User,
        id: i64,
        reach: &Reach,
        memory: Option<Vec<Line>>,
        history: &[Message],
        session: &Session,
        message: NewMessage,
        reading: Reading,
    ) -> ApiResult<(i64, Masked, Session)> {
        let title = title_of(&message.content);
        let clear = !message.anonymize;
        let document = reading.document;
        let marks = Marks {
            // A file that does not say so: nothing in it is taken for typed.
            pasted: message.pasted || (document && reading.typed == 0),
            document,
            ..Marks::default()
        };
        let place = Place {
            project: reach.project_id,
            joint: reach.joint,
        };
        let draft = self
            .draft(
                user,
                place,
                memory,
                history,
                session,
                message.content,
                !clear,
            )
            .await?;
        let (username, shared) = (user.username.clone(), reach.shared);
        self.run(move |store| {
            if clear {
                store.audit(&AuditEvent {
                    username: &username,
                    event: "message.clear",
                    target: Some(&format!("conversation {id}")),
                })?;
            }
            store.distrust(id, &username, document)?;
            let basis = Basis {
                project: draft.project.as_ref().map(|project| &project.content),
                shared,
                memory: draft.memory.as_deref().unwrap_or_default(),
            };
            let mask = |session: &mut Session| {
                let masked = draft.mask(session)?;
                Ok((masked.question.clone(), (masked, session.clone())))
            };
            let stored =
                store.add_user_message(&username, id, &basis, &title, (clear, marks), mask)?;
            Ok(stored.map(|(message, (masked, session))| (message, masked, session)))
        })
        .await?
        .ok_or_else(ApiError::not_found)
    }

    /// Sends a conversation that the client keeps itself. Each text comes with
    /// whether the user wrote it, and the last one is the question. `context`
    /// goes before the question. `memory` names the mapping to keep from one
    /// call to the next.
    pub(crate) async fn relay(
        &self,
        user: &User,
        wanted: &Wanted,
        texts: Vec<(bool, String)>,
        context: Option<String>,
        anonymize: bool,
        memory: Option<String>,
    ) -> ApiResult<Started> {
        let contract = self.contract(user, wanted, None).await?;
        let session_id = memory.clone().unwrap_or_else(|| "extension".into());
        let mut activity = activity(user, "extension", &contract, session_id);
        let username = user.username.clone();
        let language = self
            .run(move |store| Ok(store.preferences(&username)?.remove("language")))
            .await?;
        let from_user: Vec<bool> = texts.iter().map(|text| text.0).collect();

        let (mut texts, context, session) = if anonymize {
            let mut said: Vec<Said> = (0..texts.len())
                .map(|index| {
                    let (from_user, text) = &texts[index];
                    Said::next(&texts[..index], *from_user, text.clone())
                })
                .collect();
            // The context is a text of its own: joined to the question, it
            // would hide that the question answers the previous message.
            let has_context = context.is_some();
            let before_question = said.len().saturating_sub(1);
            said.splice(before_question..before_question, context.map(Said::alone));
            match self.mask_texts(user, said, memory).await {
                Ok((mut texts, session)) => {
                    let context = has_context.then(|| texts.remove(before_question));
                    for part in context.iter().chain(texts.last()) {
                        for (entity, count) in &part.counts {
                            *activity.counts.entry(entity.clone()).or_default() += count;
                        }
                    }
                    let texts: Vec<String> = texts.into_iter().map(|m| m.text).collect();
                    (texts, context.map(|m| m.text), session)
                }
                Err(error) => return Err(self.blocked(activity, error).await),
            }
        } else {
            let username = user.username.clone();
            self.run(move |store| {
                store.audit(&AuditEvent {
                    username: &username,
                    event: "message.clear",
                    target: Some("extension"),
                })
            })
            .await?;
            let texts = texts.into_iter().map(|text| text.1).collect();
            (texts, context, Session::new())
        };
        if let (Some(context), Some(question)) = (context, texts.last_mut()) {
            question.insert_str(0, &context);
        }
        let question = texts.last().cloned().unwrap_or_default();
        let turns = from_user.into_iter().zip(texts);
        self.start(
            user,
            Outgoing {
                contract,
                language,
                project: None,
                memory: None,
                heard: Heard::default(),
                used: None,
                knowledge: None,
                turns: turns.map(|(user, text)| turn(user, text)).collect(),
                question,
                author: None,
                session,
                activity,
                conversation: None,
                hold: None,
                offer: Offer::default(),
                origins: BTreeSet::new(),
                foreign: true,
            },
        )
        .await
    }

    /// Masks a whole conversation.
    async fn mask_texts(
        &self,
        user: &User,
        said: Vec<Said>,
        memory: Option<String>,
    ) -> ApiResult<(Vec<Anonymized>, Session)> {
        let findings = self.find_sensitive(&user.username, said).await?;
        self.run(move |store| {
            let mask = |session: &mut Session| Ok((findings.mask(session)?, session.clone()));
            match memory {
                Some(id) => store.change_session(&id, mask),
                None => mask(&mut Session::new()),
            }
        })
        .await
    }

    /// Records the request, then writes the reply in the background. The reply
    /// stops when nobody follows it any more.
    async fn start(&self, user: &User, outgoing: Outgoing) -> ApiResult<Started> {
        let Outgoing {
            contract,
            language,
            project,
            memory,
            heard,
            turns,
            question,
            author,
            session,
            activity,
            conversation,
            hold,
            used,
            knowledge,
            mut offer,
            origins,
            foreign,
        } = outgoing;
        if let Some(kept) = &conversation {
            let remotes = std::mem::take(&mut offer.remotes);
            offer.remotes = self
                .clean_remotes(user, kept.place, kept.owner.clone(), remotes)
                .await?;
        }
        let system = system_prompt(
            language.as_deref(),
            project.as_deref(),
            memory.as_ref().map(|memory| memory.0.as_str()),
            author.is_some(),
            !offer.is_empty(),
        );
        // Refused here rather than once the question is recorded as sent.
        ChatRequest::new(contract.model.as_str(), Some(system.clone()), turns.clone())
            .map_err(|error| explain(&error, contract.company()))?;
        let id = conversation.as_ref().map(|kept| kept.id);
        // What cannot be recorded is not sent.
        self.run(move |store| {
            if !activity.counts.is_empty() {
                store.audit_masking(&activity.user, id, &activity.counts)?;
            }
            store.record_activity(&activity)
        })
        .await?;

        let (sender, progress) = watch::channel(Progress::Writing {
            text: String::new(),
            steps: Arc::default(),
        });
        let started = Started {
            progress,
            question,
            author,
            shared: hold.as_ref().is_some_and(|hold| hold.shared),
            question_id: conversation.as_ref().map(|kept| kept.question_id),
            provider: contract.provider_id.clone(),
            model: contract.model.clone(),
            source: contract.source,
            connection: contract.connection_name.clone(),
            knowledge,
            heard,
        };
        let mut exchange = Exchange {
            state: self.clone(),
            user: user.clone(),
            contract,
            session,
            conversation,
            used,
            memory: memory.map_or(0, |memory| memory.1),
            system,
            turns,
            offer,
            origins,
            foreign,
            budget: Budget::default(),
        };
        tokio::spawn(async move {
            let (shared, slot, mut pass) = match hold {
                Some(hold) => (hold.shared, Some(hold.slot), Some(hold.pass)),
                None => (false, None, None),
            };
            // Nobody reads any more, somebody stops it, or the asker loses
            // the right to read it.
            let over = async {
                tokio::select! {
                    () = sender.closed(), if !shared => {}
                    () = stopped(slot.as_ref()) => {}
                    () = lost(pass.as_mut()) => {}
                }
            };
            let stage = Stage {
                progress: &sender,
                slot: slot.as_ref(),
            };
            let end = exchange.run(&stage, Box::pin(over).as_mut()).await;
            let end = match end {
                Ok(answer) => {
                    if let Some(slot) = slot {
                        slot.done();
                    }
                    Progress::Done(Arc::new(answer))
                }
                Err(error) => {
                    if let Some(slot) = slot {
                        slot.failed(error.clone());
                    }
                    let (text, steps) = match &*sender.borrow() {
                        Progress::Writing { text, steps } => (text.clone(), Arc::clone(steps)),
                        _ => Default::default(),
                    };
                    Progress::Failed { error, text, steps }
                }
            };
            sender.send_replace(end);
        });
        Ok(started)
    }
}

fn title_of(content: &str) -> String {
    content.trim().chars().take(TITLE_CHARS).collect()
}

/// The account to go on with: that of the last reply, and where several people
/// write, that of the last one that this user asked for. Nobody inherits the
/// account of somebody else.
fn last_account(history: &[Message], username: &str, joint: bool) -> Option<(String, i64)> {
    let fits = |message: &&Message| {
        !message.from_user
            && (!joint
                || message.author.eq_ignore_ascii_case(username)
                    && message.connection_id != Some(PERSONAL))
    };
    let last = history.iter().rev().find(fits)?;
    Some((last.provider.clone()?, last.connection_id?))
}

/// A stored message as its readers see it.
pub fn shown(message: &Message, session: &Session) -> String {
    if message.clear && message.from_user {
        // Typed as it is: a text that looks like a token was not made by us.
        return message.content.clone();
    }
    let everything = RestorePolicy::everything();
    session
        .restore(&message.content, Escape::None, &everything)
        .text
}

fn turn(from_user: bool, text: String) -> Turn {
    let text = SafeText::assume_already_anonymized(text);
    if from_user {
        Turn::user(text)
    } else {
        Turn::assistant(text)
    }
}

/// A question as the model reads it. `author` is a token, never a name.
fn signed(author: Option<&str>, text: &str) -> String {
    match author {
        Some(author) => format!("[From {author}]\n{text}"),
        None => text.to_owned(),
    }
}

/// What each message of the history recalls of the tools: the question that
/// used them says so, whoever of the question or the reply holds the steps.
/// Only the last ones: the context of a model is not endless.
fn recalls(history: &[Message]) -> Vec<Option<String>> {
    let mut recalls = vec![None; history.len()];
    let mut question = None;
    for (index, message) in history.iter().enumerate() {
        if message.from_user {
            question = Some(index);
        }
        if let (Some(question), Some(text)) = (question, recalled(&message.steps)) {
            recalls[question] = Some(text);
        }
    }
    let used = recalls.iter_mut().rev().filter(|recall| recall.is_some());
    used.skip(RECALLED).for_each(|recall| *recall = None);
    recalls
}

/// The history to send. `speakers` are the names of the authors with their
/// tokens, empty when there is only one. `masked` replaces the messages that were in clear, one
/// for one: anything else is an error, never their text. `None` when the user
/// chose to send this message in clear too.
fn past_turns(
    history: Vec<Message>,
    masked: Option<Vec<String>>,
    speakers: &[(String, String)],
) -> ApiResult<Vec<Turn>> {
    let unmatched = || ApiError::internal("earlier messages in clear were not all masked");
    let author = |message: &Message| {
        if speakers.is_empty() || !message.from_user {
            return Ok(None);
        }
        let known = |speaker: &&(String, String)| speaker.0.eq_ignore_ascii_case(&message.author);
        let found = speakers.iter().find(known).map(|(_, token)| Some(token));
        found.ok_or_else(|| ApiError::internal("the author of a message was not masked"))
    };
    let in_clear = masked.is_none();
    let mut masked = masked.into_iter().flatten();
    let recalls = recalls(&history);
    let turns: Vec<Turn> = history
        .into_iter()
        .zip(recalls)
        .map(|(message, recall)| {
            let author = author(&message)?;
            let text = if message.clear && !in_clear {
                masked.next().ok_or_else(unmatched)?
            } else {
                message.content
            };
            // The tools of the last answer, kept for the questions to come.
            let text = text + recall.as_deref().unwrap_or_default();
            let author = author.map(String::as_str);
            Ok(turn(message.from_user, signed(author, &text)))
        })
        .collect::<ApiResult<_>>()?;
    match masked.next() {
        None => Ok(turns),
        Some(_) => Err(unmatched()),
    }
}

/// Waits until somebody stops a reply, for ever when it has no place.
async fn stopped(slot: Option<&Slot>) {
    match slot {
        Some(slot) => slot.stopped().await,
        None => std::future::pending().await,
    }
}

/// Waits until a right is lost, for ever when there is none to lose.
async fn lost(pass: Option<&mut Pass>) {
    match pass {
        Some(pass) => pass.lost().await,
        None => std::future::pending().await,
    }
}

impl Started {
    /// The reply is for several people: it does not stop with this request.
    pub fn outlives_its_asker(&self) -> bool {
        self.shared
    }

    /// Waits for the whole reply.
    pub async fn answer(&mut self) -> ApiResult<Arc<Answer>> {
        loop {
            match &*self.progress.borrow_and_update() {
                Progress::Writing { .. } => {}
                Progress::Done(answer) => return Ok(Arc::clone(answer)),
                Progress::Failed { error, .. } => return Err(error.clone()),
            }
            if self.progress.changed().await.is_err() {
                return Err(ApiError::internal("an exchange stopped without a result"));
            }
        }
    }

    /// Server-sent events: `{"text", "steps"}` with everything written so far
    /// and what was asked of the tools, then
    /// what `done` builds, or `{"error", "code", "text"}`. They end without a
    /// word when the right to read them, if it is given, is lost.
    pub fn events(
        self,
        right: Option<(Pass, Seat)>,
        done: impl Fn(&Self, &Answer) -> Value + Send + 'static,
    ) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
        let following = Some((self, right, done));
        let events = stream::unfold(following, |following| async move {
            let (mut started, mut right, done) = following?;
            loop {
                let pass = right.as_mut().map(|(pass, _)| pass);
                let crashed = tokio::select! {
                    biased;
                    () = lost(pass) => return None,
                    changed = started.progress.changed() => changed.is_err(),
                };
                if let Some((pass, _)) = &mut right {
                    if !pass.still().await {
                        return None;
                    }
                }
                let (event, last) = match &*started.progress.borrow() {
                    Progress::Writing { .. } if crashed => (
                        json!({ "error": "Internal error.", "code": "internal" }),
                        true,
                    ),
                    Progress::Writing { text, steps } if text.is_empty() && steps.is_empty() => {
                        continue;
                    }
                    Progress::Writing { text, steps } if steps.is_empty() => {
                        (json!({ "text": text }), false)
                    }
                    Progress::Writing { text, steps } => {
                        (json!({ "text": text, "steps": &**steps }), false)
                    }
                    Progress::Done(answer) => (done(&started, answer), true),
                    Progress::Failed { error, text, steps } => (
                        json!({ "error": error.detail(), "code": error.code(), "text": text,
                            "steps": &**steps }),
                        true,
                    ),
                };
                let event = Event::default().data(event.to_string());
                return Some((Ok(event), (!last).then_some((started, right, done))));
            }
        });
        Sse::new(events).keep_alive(KeepAlive::default())
    }
}

/// Whose account a connection identifier stands for.
pub fn source_of(connection_id: i64) -> Source {
    if connection_id == PERSONAL {
        Source::Personal
    } else {
        Source::Company
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_in_clear_is_never_sent_for_lack_of_its_mask() {
        let message = |content: &str, clear| Message {
            id: 1,
            from_user: true,
            author: "alice".into(),
            content: content.into(),
            clear,
            created_at: 0.0,
            provider: None,
            model: None,
            connection_id: None,
            knowledge: None,
            steps: Vec::new(),
            marks: Marks::default(),
        };
        let history = || vec![message("<PERSON_1>", false), message("Zoé Lebrun", true)];
        let masked = |texts: &[&str]| Some(texts.iter().map(|text| (*text).into()).collect());
        let sent = |masked| past_turns(history(), masked, &[]).map(drop);
        assert!(sent(masked(&[])).is_err(), "one is missing");
        assert!(
            sent(masked(&["<PERSON_1>", "<PERSON_2>"])).is_err(),
            "one too many"
        );
        assert_eq!(
            past_turns(history(), masked(&["<PERSON_1>"]), &[])
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            past_turns(history(), None, &[]).unwrap().len(),
            2,
            "their choice"
        );
        // A name without its token is an error too, in clear or not.
        let bob = [("bob".to_owned(), "<PERSON_9>".to_owned())];
        assert!(past_turns(history(), None, &bob).is_err());
    }
}
