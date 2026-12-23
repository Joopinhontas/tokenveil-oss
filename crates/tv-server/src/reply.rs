//! Writes one reply: the model answers, asks for tools, reads what they gave,
//! and goes on until it has nothing more to ask.
//!
//! What a tool gives is the text of strangers. It is searched and masked with
//! the mapping of the conversation, and stored, before the model reads it. If
//! that cannot be done, the reply ends there.

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use futures_util::stream::StreamExt;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::time::{timeout_at, Instant};
use tv_core::{DetectOptions, Detected, Escape, RestorePolicy, Session, StreamRestorer};
use tv_providers::{
    ChatEvent, ChatRequest, FinishReason, ProviderError, Role, SafeText, ToolAnswer, ToolCall,
    Turn, Usage,
};

use crate::ai::{explain, Contract};
use crate::api::shares::readable;
use crate::chat::{Answer, Progress};
use crate::connectors::link::{Call, Failed};
use crate::connectors::offered::{self, Remote, LONGEST};
use crate::draft::Place;
use crate::error::{ApiError, ApiResult};
use crate::live::Slot;
use crate::state::ServerState;
use crate::store::{AuditEvent, LeftOut, Marks, Reply, UsageRecord, Used, User};
use crate::tools::{
    code, disguise, not_sent, search, Offer, Origin, Source, Status, Step, CODE, TOOL_FAILED, WEB,
};
use crate::veil::Said;

/// Times the model may be asked to go on within one reply.
const ROUNDS: usize = 8;
/// Calls of one reply. Those that the provider does by itself count too.
const CALLS: usize = 12;
/// What the model may read of one call, in characters.
const RESULT: usize = 10_000;
/// The same for the whole reply.
const RESULTS: usize = 60_000;

/// The stored conversation that receives a reply.
pub struct Kept {
    pub id: i64,
    pub question_id: i64,
    /// The question was sent in clear.
    pub clear: bool,
    pub place: Place,
    /// Owner of the project: their terms are masked too.
    pub owner: Option<String>,
}

/// A request that is being answered.
pub struct Exchange {
    pub state: ServerState,
    pub user: User,
    pub contract: Contract,
    pub session: Session,
    pub conversation: Option<Kept>,
    pub used: Option<Used>,
    /// Lines of the memory of the asker that go with the question.
    pub memory: usize,
    pub system: SafeText,
    pub turns: Vec<Turn>,
    pub offer: Offer,
    /// What the model has read that may hide a value: whatever leaves then
    /// is shown to a person first.
    pub origins: BTreeSet<Origin>,
    /// The conversation holds a text that its asker did not write and that
    /// no connector gave: a document, the texts of a project, the words of a
    /// colleague, a page of the web. It may order a call, so a connector is
    /// then asked nothing without a word of the asker.
    pub foreign: bool,
    pub budget: Budget,
}

/// Where a reply is shown while it is written.
pub struct Stage<'a> {
    pub progress: &'a watch::Sender<Progress>,
    pub slot: Option<&'a Slot>,
}

impl Stage<'_> {
    fn write(&self, more: &str, answer: &Answer) {
        if let Some(slot) = self.slot {
            slot.write(more);
        }
        self.progress.send_replace(Progress::Writing {
            text: answer.text.clone(),
            steps: Arc::clone(&answer.steps),
        });
    }
}

/// How one round of the model ended.
enum Round {
    Finished,
    /// Somebody stopped it, or nobody may read it any more.
    Over,
    Asked(Turn),
    Paused(Turn),
}

/// A call that ended, or the end of the whole reply.
enum Served {
    Answer(ToolAnswer),
    Over,
}

type Over<'a> = Pin<&'a mut (dyn Future<Output = ()> + Send + 'a)>;

impl Exchange {
    /// Returns the answer once it is stored. `over` ends when the reply has to
    /// stop.
    pub async fn run(&mut self, stage: &Stage<'_>, mut over: Over<'_>) -> ApiResult<Answer> {
        let mut answer = Answer::default();
        answer.marks.memory = self.memory;
        let mut usage = Usage::default();
        self.write(stage, &mut over, &mut answer, &mut usage)
            .await?;
        if self.conversation.is_none() {
            answer.mapping = used_tokens(&self.session, &answer.masked);
        }
        if let Some(slot) = stage.slot {
            slot.ending();
        }
        self.store(answer.masked.clone(), answer.marks, usage)
            .await?;
        Ok(answer)
    }

    async fn write(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        usage: &mut Usage,
    ) -> ApiResult<()> {
        for round in 0..=ROUNDS {
            let mut ended = self.round(stage, over, answer, usage).await;
            // Without the tools of the connectors first, then without any.
            while let Err(ProviderError::Rejected { status, .. }) = &ended {
                if round > 0 || !(400..500).contains(status) || !self.drops_tools(answer) {
                    break;
                }
                ended = self.round(stage, over, answer, usage).await;
            }
            let verdict = ended.as_ref().map(drop);
            self.state
                .note_contract(self.contract.connection_id, verdict)
                .await;
            let ended = ended.map_err(|error| {
                tracing::warn!(
                    provider = self.contract.provider_id,
                    code = error.code(),
                    "an AI provider failed"
                );
                explain(&error, self.contract.company())
            })?;
            match ended {
                Round::Finished | Round::Over => return Ok(()),
                Round::Paused(turn) => self.turns.push(turn),
                Round::Asked(turn) => {
                    let last = round + 1 >= ROUNDS;
                    let mut answers = Vec::with_capacity(turn.calls.len());
                    for call in &turn.calls {
                        let left = if last { None } else { self.budget.take() };
                        match self.serve(stage, over, answer, call, left).await? {
                            Served::Answer(answer) => {
                                self.budget.spent(answer.text.as_str());
                                answers.push(answer);
                            }
                            Served::Over => {
                                answer.marks.truncated = true;
                                return Ok(());
                            }
                        }
                    }
                    self.turns.push(turn);
                    self.turns.push(Turn::answers(answers));
                }
            }
        }
        // The model was told to answer, and still asks.
        answer.marks.truncated = true;
        Ok(())
    }

    /// Some models refuse a request that offers tools. They are remembered,
    /// and answer without. What a connector describes is tried first: a
    /// service must not be able to close the tools of a model for everybody.
    fn drops_tools(&mut self, answer: &mut Answer) -> bool {
        if self.offer.is_empty() {
            return false;
        }
        if !self.offer.remotes.is_empty() {
            tracing::warn!(
                provider = self.contract.provider_id,
                "a provider refused a request with the tools of connectors: they are left out"
            );
            self.offer.remotes.clear();
            answer.marks.left_out = Some(LeftOut::Connectors);
            return true;
        }
        self.state
            .note_without_tools(&self.contract.provider_id, &self.contract.model);
        self.offer = Offer::default();
        answer.marks.left_out = Some(LeftOut::Tools);
        true
    }

    /// Follows one round to its end. When the reply is over, what was
    /// received so far is the reply.
    async fn round(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        usage: &mut Usage,
    ) -> Result<Round, ProviderError> {
        let request = ChatRequest::new(
            self.contract.model.as_str(),
            Some(self.system.clone()),
            self.turns.clone(),
        )?;
        let mut request = request.with_tools(self.offer.tools());
        // A reply that was cut in the middle of a search goes on with its tool.
        let cut = self
            .turns
            .last()
            .is_some_and(|turn| turn.role == Role::Assistant);
        let searches = self.budget.calls_left().max(usize::from(cut));
        if self.offer.provider_web && searches > 0 {
            request = request.with_provider_search(searches);
        }
        // What ends a reply goes first: nothing more must come after it.
        let mut events = tokio::select! {
            biased;
            () = &mut *over => {
                // Stopped between two rounds: the model had more to say.
                answer.marks.truncated = !self.turns.last().is_none_or(|turn| turn.answers.is_empty());
                return Ok(Round::Over);
            }
            events = self.contract.provider.stream_chat(request) => events?,
        };
        let mut restorer = StreamRestorer::new(Escape::None, RestorePolicy::everything());
        let mut apart = !answer.text.is_empty();
        let mut asked = None;
        let end = loop {
            let event = tokio::select! {
                biased;
                () = &mut *over => {
                    answer.marks.truncated = true;
                    break Ok(Round::Over);
                }
                event = events.next() => event,
            };
            match event {
                Some(Ok(ChatEvent::Text(chunk))) => {
                    if std::mem::take(&mut apart) {
                        answer.masked.push_str("\n\n");
                        answer.text.push_str("\n\n");
                        stage.write("\n\n", answer);
                    }
                    answer.masked.push_str(&chunk);
                    let ready = restorer.push(&self.session, &chunk);
                    if !ready.is_empty() {
                        answer.text.push_str(&ready);
                        stage.write(&ready, answer);
                    }
                }
                Some(Ok(ChatEvent::Searched {
                    query,
                    sources,
                    failed,
                })) => {
                    self.budget.calls += 1;
                    self.foreign = true;
                    let sources = sources.into_iter().filter_map(|found| {
                        Some(Source {
                            url: search::web_address(&found.url)?,
                            title: search::tidy(&found.title),
                        })
                    });
                    let step = Step {
                        by_provider: true,
                        sources: sources.collect(),
                        ..Step::new(WEB, search::tidy(&query), Status::Done)
                    };
                    let step = if failed {
                        step.failed("search_refused")
                    } else {
                        step
                    };
                    // Already done elsewhere: it is shown even if it cannot
                    // be stored.
                    if let Ok(Some(step)) = self.open_step(step, "tool.web").await {
                        self.show(stage, answer, &step);
                    }
                }
                Some(Ok(ChatEvent::Asked(turn))) => asked = Some(turn),
                Some(Ok(ChatEvent::Done {
                    reason,
                    usage: counted,
                })) => {
                    let counted = counted.unwrap_or_default();
                    usage.input += counted.input;
                    usage.output += counted.output;
                    usage.cached += counted.cached;
                    answer.marks.truncated = reason == FinishReason::Length;
                    break Ok(match (asked, reason) {
                        (Some(turn), FinishReason::Paused) => Round::Paused(turn),
                        (Some(turn), _) => Round::Asked(turn),
                        (None, _) => Round::Finished,
                    });
                }
                Some(Err(error)) => break Err(error),
                None => break Err(ProviderError::Interrupted),
            }
        };
        // The restorer keeps a token at the end of the text until it knows
        // what follows it: nothing does, however the reply ended.
        let rest = restorer.finish(&self.session);
        if !rest.is_empty() {
            answer.text.push_str(&rest);
            stage.write(&rest, answer);
        }
        end
    }

    /// Does what the model asks. `left` is what it may still read, `None` when
    /// it has to answer now.
    async fn serve(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        call: &ToolCall,
        left: Option<usize>,
    ) -> ApiResult<Served> {
        let said = |text: String, failed: bool| {
            Ok(Served::Answer(ToolAnswer {
                id: call.id.clone(),
                name: call.name.clone(),
                text: SafeText::assume_already_anonymized(text),
                failed,
            }))
        };
        let Some(left) = left else {
            return said(ENOUGH.into(), true);
        };
        let input: Value = serde_json::from_str(&call.input).unwrap_or_default();
        let step = match call.name.as_str() {
            WEB if self.offer.web.is_some() => {
                let words = search::tidy(input["query"].as_str().unwrap_or_default());
                if words.is_empty() {
                    return said("The field \"query\" is empty.".into(), true);
                }
                self.search(stage, over, answer, words).await?
            }
            CODE if self.offer.code => {
                let program = input["code"].as_str().unwrap_or_default();
                if program.trim().is_empty() || program.len() > code::LONGEST {
                    return said("The field \"code\" is empty or too long.".into(), true);
                }
                let Some(program) = code::readable_program(program) else {
                    return said(UNSEEN.into(), true);
                };
                self.run_code(stage, over, answer, program).await?
            }
            name => {
                let mut remotes = self.offer.remotes.iter();
                let Some(remote) = remotes.find(|remote| remote.name == name).cloned() else {
                    return said("There is no such tool.".into(), true);
                };
                if !input.is_object() || call.input.len() > LONGEST {
                    return said(
                        "The arguments are not an object, or are too long.".into(),
                        true,
                    );
                }
                self.use_connector(stage, over, answer, remote, input)
                    .await?
            }
        };
        let Some(step) = step else {
            return Ok(Served::Over);
        };
        if let Some(origin) = step.origin() {
            // The model may now know a value in a form that nothing can find.
            self.origins.insert(origin);
            self.offer.close_provider_web();
            if let (Origin::Connector(_), Some(kept)) = (origin, &self.conversation) {
                // Like a document: those who accepted every program in
                // advance have not seen it.
                let (id, username) = (kept.id, self.user.username.clone());
                self.state
                    .run(move |store| store.distrust(id, &username, true))
                    .await?;
            }
        }
        // A page of the web gives orders as well as a document does.
        self.foreign |= step.tool == WEB && step.status == Status::Done;
        let failed = step.status == Status::Failed;
        let text = code::cut(step.output, RESULT.min(left));
        said(text, failed)
    }

    /// `None` when the reply is over.
    async fn search(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        words: String,
    ) -> ApiResult<Option<Step>> {
        // A value that the model guessed leaves as its token, and one that it
        // was told to spell out does not leave at all.
        let (words, hidden) = self.swept(vec![words]).await?;
        let words = words.join(" ");
        let asks = !hidden && !self.origins.is_empty();
        let status = if asks {
            Status::Waiting
        } else {
            Status::Running
        };
        let step = Step::new(WEB, words.clone(), status);
        let Some(mut step) = self.open_step(step, "tool.web").await? else {
            return Ok(None);
        };
        if asks {
            match self.ask(stage, over, answer, &mut step).await? {
                Word::Yes => {}
                Word::No => return Ok(Some(step)),
                Word::Over => return Ok(None),
            }
        }
        self.show(stage, answer, &step);
        if hidden {
            let step = Step {
                output: "The search was not made: its words hide a protected value.".into(),
                ..step
            };
            return self.fail(stage, answer, step, "disguised").await.map(Some);
        }
        let Some(address) = self.offer.web.clone() else {
            return Ok(None);
        };
        let client = self.state.web_client()?;
        let found = tokio::select! {
            biased;
            () = &mut *over => return self.stop(stage, answer, step).await,
            found = search::search(&client, &address, &words) => found,
        };
        let found = match found {
            Ok(found) => found,
            Err(trouble) => {
                let step = Step {
                    output: trouble.explained().into(),
                    ..step
                };
                return self
                    .fail(stage, answer, step, trouble.code())
                    .await
                    .map(Some);
            }
        };
        let texts = found
            .into_iter()
            .flat_map(|found| [found.source.title, found.source.url, found.extract]);
        let end = {
            let step = step.clone();
            move |masked: Vec<String>| {
                let mut step = step;
                let mut results = Vec::new();
                for (index, found) in masked.as_chunks::<3>().0.iter().enumerate() {
                    let [title, url, extract] = found.clone();
                    results.push(format!("{}. {title}\n{url}\n{extract}", index + 1));
                    step.sources.push(Source { title, url });
                }
                step.output = if results.is_empty() {
                    "Nothing was found.".to_owned()
                } else {
                    results.join("\n\n")
                };
                step.status = Status::Done;
                step
            }
        };
        self.end(
            stage,
            over,
            answer,
            step,
            texts.collect(),
            Hidden::Ignored,
            end,
        )
        .await
    }

    /// Calls a tool of a connector with the account of the asker. `None` when
    /// the reply is over.
    async fn use_connector(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        remote: Remote,
        arguments: Value,
    ) -> ApiResult<Option<Step>> {
        let (texts, hidden) = self.swept(offered::texts(&arguments)).await?;
        let arguments = offered::with_texts(&arguments, &mut texts.into_iter());
        let values = offered::values(&arguments);
        let hidden = hidden || disguise::hides_a_value(&values, &self.session);
        let here = Origin::Connector(remote.via.connector);
        // Reading again where something was read gives nothing to anybody new.
        let carries = self.foreign || self.origins.iter().any(|origin| *origin != here);
        let asks = !hidden && (carries || !remote.via.reads);
        let step = Step {
            via: Some(remote.via.clone()),
            ..Step::new(
                &remote.name,
                offered::written(&arguments),
                if asks {
                    Status::Waiting
                } else {
                    Status::Running
                },
            )
        };
        let Some(mut step) = self.open_step(step, "tool.connector").await? else {
            return Ok(None);
        };
        if asks {
            match self.ask(stage, over, answer, &mut step).await? {
                Word::Yes => {}
                Word::No => return Ok(Some(step)),
                Word::Over => return Ok(None),
            }
        }
        self.show(stage, answer, &step);
        if hidden {
            let step = Step {
                output: "The call was not made: its arguments hide a protected value.".into(),
                ..step
            };
            return self.fail(stage, answer, step, "disguised").await.map(Some);
        }
        // What leaves is read from what was shown.
        let leaves = step.leaves(&self.session).unwrap_or_default();
        let call = Call {
            connector: remote.via.connector,
            tool: remote.via.tool.clone(),
            digest: remote.digest.clone(),
            real_values: remote.via.real_values,
            agreed: asks,
            arguments: serde_json::from_str(&leaves).map_err(ApiError::internal)?,
        };
        let made = tokio::select! {
            biased;
            () = &mut *over => return self.stop(stage, answer, step).await,
            made = self.state.call_connector(&self.user, &call) => made,
        };
        let said = match made {
            Ok(said) => said,
            Err(Failed::Trouble(trouble)) => {
                step.output = trouble.explained().to_owned();
                let failed = self.fail(stage, answer, step, trouble.code()).await;
                return failed.map(Some);
            }
            Err(Failed::Here(error)) => {
                self.fail(stage, answer, step, error.code()).await?;
                return Err(error);
            }
        };
        let end = {
            let step = step.clone();
            move |mut masked: Vec<String>| {
                let step = Step {
                    output: masked.pop().unwrap_or_default(),
                    status: Status::Done,
                    ..step
                };
                if said.failed {
                    step.failed(TOOL_FAILED)
                } else {
                    step
                }
            }
        };
        let text = code::cut(said.text, code::OUTPUT);
        self.end(stage, over, answer, step, vec![text], Hidden::Lines, end)
            .await
    }

    /// Asks the page of the user to run a program, and waits for its report.
    /// `None` when the reply is over.
    async fn run_code(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        program: String,
    ) -> ApiResult<Option<Step>> {
        let Some(slot) = stage.slot else {
            return Ok(None);
        };
        let step = Step {
            trusted: self.trusts_programs().await?,
            ..Step::new(CODE, program, Status::Waiting)
        };
        let Some(mut step) = self.open_step(step, "tool.code").await? else {
            return Ok(None);
        };
        // Open before the page can see the call.
        let mut reports = slot.call(step.id);
        self.show(stage, answer, &step);
        let end = tokio::select! {
            biased;
            () = &mut *over => return self.stop(stage, answer, step).await,
            end = self.follow_code(stage, answer, &mut step, &mut reports) => end,
        };
        let code = match end {
            code::Report::Done {
                output,
                error,
                files,
            } => {
                let files = code::tidy_files(files);
                let mut texts = vec![code::tidy(output, error)];
                texts.extend(files.iter().map(|file| file.name.clone()));
                let end = {
                    let step = step.clone();
                    move |mut masked: Vec<String>| {
                        let names = masked.split_off(1);
                        let mut step = step;
                        step.files = files;
                        for (file, name) in step.files.iter_mut().zip(names) {
                            file.name = name;
                        }
                        step.output = masked.pop().unwrap_or_default();
                        if !step.files.is_empty() {
                            let names = step.files.iter().map(|file| file.name.as_str());
                            let names: Vec<&str> = names.collect();
                            step.output.push_str("\nFiles given to the user: ");
                            step.output.push_str(&names.join(", "));
                        }
                        step.status = Status::Done;
                        step
                    }
                };
                return self
                    .end(stage, over, answer, step, texts, Hidden::Whole, end)
                    .await;
            }
            code::Report::Refused => "refused",
            code::Report::Stopped => "stopped",
            code::Report::Failed { reason } => reason.code(),
            _ => "closed",
        };
        step.output = code::explained(code).to_owned();
        self.fail(stage, answer, step, code).await.map(Some)
    }

    /// Whether the user accepted every program of this conversation, and
    /// nothing came since that they have not seen.
    async fn trusts_programs(&self) -> ApiResult<bool> {
        let Some(kept) = &self.conversation else {
            return Ok(false);
        };
        let (id, username) = (kept.id, self.user.username.clone());
        let choice = self
            .state
            .run(move |store| store.tool_choice(&username, id))
            .await?;
        Ok(choice.is_some_and(|choice| choice.trusted))
    }

    /// Shows the asker exactly what is about to leave, and waits for their
    /// word. Only they can give it, for this call and no other.
    async fn ask(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        step: &mut Step,
    ) -> ApiResult<Word> {
        let Some(slot) = stage.slot else {
            return Ok(Word::Over);
        };
        // Open before the page can see the call.
        let mut reports = slot.call(step.id);
        self.show(stage, answer, step);
        let refusal = tokio::select! {
            biased;
            () = &mut *over => {
                self.fail(stage, answer, step.clone(), "stopped").await?;
                return Ok(Word::Over);
            }
            refusal = heard(&mut reports) => refusal,
        };
        match refusal {
            None => {
                step.status = Status::Running;
                Ok(Word::Yes)
            }
            Some(error) => {
                step.output = not_sent(error).to_owned();
                *step = self.fail(stage, answer, step.clone(), error).await?;
                Ok(Word::No)
            }
        }
    }

    /// Waits for the last report of the page.
    async fn follow_code(
        &self,
        stage: &Stage<'_>,
        answer: &mut Answer,
        step: &mut Step,
        reports: &mut mpsc::Receiver<code::Report>,
    ) -> code::Report {
        let latest = Instant::now() + code::LONGEST_CALL;
        let mut silent = Instant::now() + code::TAKEN_WITHIN;
        loop {
            match timeout_at(silent.min(latest), reports.recv()).await {
                Ok(Some(code::Report::Waiting)) => {}
                Ok(Some(code::Report::Running)) => {
                    if step.status != Status::Running {
                        step.status = Status::Running;
                        self.show(stage, answer, step);
                    }
                }
                Ok(Some(end)) => return end,
                Ok(None) | Err(_) => return code::Report::Closed,
            }
            silent = Instant::now() + code::SILENCE;
        }
    }

    /// Texts written by the model with the known values replaced, and whether
    /// they hide one, each alone or all together.
    async fn swept(&self, texts: Vec<String>) -> ApiResult<(Vec<String>, bool)> {
        let mut session = self.session.clone();
        let swept = tokio::task::spawn_blocking(move || {
            let detected = texts.iter().map(|text| {
                let spans = Vec::new();
                (tv_core::Origin::Model, Detected { text, spans })
            });
            let detected: Vec<_> = detected.collect();
            let options = DetectOptions::default();
            let masked = session.anonymize_with_origins(&detected, &options)?;
            let texts: Vec<String> = masked.into_iter().map(|masked| masked.text).collect();
            let hidden = disguise::hides_a_value(&texts.join("\n"), &session);
            Ok((texts, hidden))
        });
        let swept: Result<_, tv_core::SessionError> = swept.await.map_err(ApiError::internal)?;
        Ok(swept?)
    }

    /// Records a call before anything leaves. `None` when the conversation is
    /// gone.
    async fn open_step(&self, step: Step, event: &'static str) -> ApiResult<Option<Step>> {
        let Some(kept) = &self.conversation else {
            return Ok(None);
        };
        let (id, question) = (kept.id, kept.question_id);
        let username = self.user.username.clone();
        let target = match &step.via {
            Some(via) => format!("conversation {id}, {} of {}", via.tool, via.name),
            None => format!("conversation {id}"),
        };
        self.state
            .run(move |store| {
                let Some(step_id) = store.add_step(id, question, &step)? else {
                    return Ok(None);
                };
                store.audit(&AuditEvent {
                    username: &username,
                    event,
                    target: Some(&target),
                })?;
                Ok(Some(Step {
                    id: step_id,
                    ..step
                }))
            })
            .await
    }

    /// Masks what came back, stores it, and only then gives it to the model.
    /// `hidden` says what to do with a value written in another form.
    #[allow(clippy::too_many_arguments)]
    async fn end(
        &mut self,
        stage: &Stage<'_>,
        over: &mut Over<'_>,
        answer: &mut Answer,
        step: Step,
        texts: Vec<String>,
        hidden: Hidden,
        end: impl FnOnce(Vec<String>) -> Step + Send + 'static,
    ) -> ApiResult<Option<Step>> {
        let analysed = tokio::select! {
            biased;
            () = &mut *over => return self.stop(stage, answer, step).await,
            analysed = self.analysed(texts) => analysed,
        };
        let findings = match analysed {
            Ok(findings) => findings,
            Err(error) => {
                self.fail(stage, answer, step, error.code()).await?;
                return Err(error);
            }
        };
        let Some(kept) = &self.conversation else {
            return Ok(None);
        };
        let (id, username) = (kept.id, self.user.username.clone());
        let withheld = Step {
            output: code::explained("disguised").to_owned(),
            ..step.clone().failed("disguised")
        };
        let ended = self.state.run(move |store| {
            store.end_step(&username, id, |session| {
                let mut completed = session.clone();
                let masked = findings.mask(&mut completed)?;
                let mut step = end(masked.into_iter().map(|masked| masked.text).collect());
                if hidden == Hidden::Lines && disguise::hides_a_value(&step.output, &completed) {
                    step.output = without_lines(&step.output, &completed);
                }
                let names = step.files.iter().map(|file| file.name.as_str());
                let names: String = names.collect::<Vec<_>>().join("\n");
                if hidden != Hidden::Ignored
                    && (disguise::hides_a_value(&step.output, &completed)
                        || disguise::hides_a_value(&names, &completed))
                {
                    return Ok(withheld);
                }
                *session = completed;
                Ok(step)
            })
        });
        match ended.await {
            Ok(Some((ended, session))) => {
                self.session = session;
                let ended = Step {
                    id: step.id,
                    ..ended
                };
                self.show(stage, answer, &ended);
                Ok(Some(ended))
            }
            Ok(None) => Ok(None),
            Err(error) => {
                self.fail(stage, answer, step, error.code()).await?;
                Err(error)
            }
        }
    }

    /// Looks for what is sensitive for the user in what a tool gave.
    async fn analysed(&self, texts: Vec<String>) -> ApiResult<crate::veil::Findings> {
        let (place, owner) = match &self.conversation {
            Some(kept) => (kept.place, kept.owner.clone()),
            None => (Place::default(), None),
        };
        let author = vec![self.user.username.clone()];
        let terms = self
            .state
            .terms_of(&self.user, place, owner, author)
            .await?
            .pop()
            .ok_or_else(|| ApiError::internal("no terms for the result of a tool"))?;
        let said = texts
            .into_iter()
            .map(|text| (Said::alone(text), Arc::clone(&terms)));
        self.state
            .find_with(&self.user.username, said.collect())
            .await
    }

    async fn fail(
        &self,
        stage: &Stage<'_>,
        answer: &mut Answer,
        step: Step,
        error: &str,
    ) -> ApiResult<Step> {
        let step = step.failed(error);
        if let Some(kept) = &self.conversation {
            let (id, stored) = (kept.id, step.clone());
            self.state
                .run(move |store| store.change_step(id, &stored))
                .await?;
        }
        self.show(stage, answer, &step);
        Ok(step)
    }

    /// The reply is over in the middle of a call.
    async fn stop(
        &self,
        stage: &Stage<'_>,
        answer: &mut Answer,
        step: Step,
    ) -> ApiResult<Option<Step>> {
        self.fail(stage, answer, step, "stopped").await?;
        Ok(None)
    }

    /// Adds a step to what the readers see, or changes it.
    fn show(&self, stage: &Stage<'_>, answer: &mut Answer, step: &Step) {
        let shown = step.shown(&self.session);
        let steps = Arc::make_mut(&mut answer.steps);
        match steps.iter_mut().find(|known| known["id"] == shown["id"]) {
            Some(known) => *known = shown,
            None => steps.push(shown),
        }
        if let Some(slot) = stage.slot {
            slot.steps(Arc::clone(&answer.steps));
        }
        stage.write("", answer);
    }

    async fn store(&mut self, reply: String, marks: Marks, usage: Usage) -> ApiResult<Option<i64>> {
        let kept = self.conversation.as_ref();
        let kept = kept.map(|kept| (kept.id, kept.question_id, kept.clear));
        let username = self.user.username.clone();
        let (provider, model) = (
            self.contract.provider_id.clone(),
            self.contract.model.clone(),
        );
        let connection_id = self.contract.connection_id;
        let connection_name = self.contract.connection_name.clone();
        let used = self.used.take();
        self.state
            .run(move |store| {
                let stored = match kept.filter(|_| !reply.is_empty()) {
                    Some((id, question, clear)) => store.add_reply(
                        &username,
                        id,
                        question,
                        &Reply {
                            content: &reply,
                            clear,
                            provider: &provider,
                            model: &model,
                            connection_id,
                            knowledge: used.as_ref(),
                            marks,
                        },
                    )?,
                    None => None,
                };
                store.record_usage(&UsageRecord {
                    username: &username,
                    connection_id,
                    connection_name: &connection_name,
                    provider: &provider,
                    model: &model,
                    input_tokens: usage.input,
                    output_tokens: usage.output,
                })?;
                Ok(stored)
            })
            .await
    }
}

const UNSEEN: &str = "The program was not run: it holds invisible characters or marks of \
direction. Write them as escapes, such as \\u200b.";

const ENOUGH: &str =
    "No more tools for this answer. Answer now with what you have, and say what is \
missing.";

/// What to do with a result where a known value is written in another form:
/// encoded, reversed, spelled out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hidden {
    /// The web knows nothing of the values.
    Ignored,
    /// A program wrote it: nothing of it is kept.
    Whole,
    /// Addresses and file names are often encoded: the lines go, and the rest
    /// only if they were not enough.
    Lines,
}

fn without_lines(text: &str, session: &Session) -> String {
    let lines = text.lines().map(|line| {
        if disguise::hides_a_value(line, session) {
            "(line withheld: it holds a protected value in another form)"
        } else {
            line
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// What a person answers to what is about to leave.
enum Word {
    Yes,
    /// The step says why.
    No,
    /// The reply ended in the meantime.
    Over,
}

/// Waits for the word of a person. `None` when they agree, otherwise why not:
/// silence is a refusal, and so is any report that is not an answer.
async fn heard(reports: &mut mpsc::Receiver<code::Report>) -> Option<&'static str> {
    let latest = Instant::now() + code::LONGEST_CALL;
    let mut silent = Instant::now() + code::TAKEN_WITHIN;
    loop {
        match timeout_at(silent.min(latest), reports.recv()).await {
            Ok(Some(code::Report::Waiting)) => {}
            Ok(Some(code::Report::Allowed)) => return None,
            Ok(Some(code::Report::Refused)) => return Some("refused"),
            _ => return Some("closed"),
        }
        silent = Instant::now() + code::SILENCE;
    }
}

/// What a reply may still ask for.
#[derive(Default)]
pub struct Budget {
    calls: usize,
    read: usize,
}

impl Budget {
    fn calls_left(&self) -> usize {
        CALLS.saturating_sub(self.calls)
    }

    /// What one more call may give, `None` when there is nothing left.
    fn take(&mut self) -> Option<usize> {
        self.calls += 1;
        let left = RESULTS.saturating_sub(self.read);
        (self.calls <= CALLS && left > 0).then_some(left)
    }

    fn spent(&mut self, text: &str) {
        self.read += text.chars().count();
    }
}

/// Real values of the tokens present in a reply, and of no other.
fn used_tokens(session: &Session, reply: &str) -> Value {
    let mut tokens = readable(session)
        .map(|mut mapping| mapping["token_to_value"].take())
        .unwrap_or_default();
    if let Some(tokens) = tokens.as_object_mut() {
        tokens.retain(|token, _| reply.contains(token.as_str()));
    }
    tokens
}
