use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::time::Duration;

use futures_util::stream::{self, Stream};
use serde_json::Value;

use crate::sse::SseParser;
use crate::{
    ChatEvent, FinishReason, ProviderError, SafeText, Secret, ToolCall, Trace, Turn, Usage,
};

/// Opens the name of a call that the provider left without one.
pub(crate) const UNNAMED: &str = "tv_call_";
/// More blocks or calls than any reply needs: a provider that sends more is
/// not followed.
const MAX_BLOCKS: usize = 2_000;

/// A reply in progress. Ends after one [`ChatEvent::Done`] or one error.
pub type ChatStream = Pin<Box<dyn Stream<Item = Result<ChatEvent, ProviderError>> + Send>>;

/// One part of a reply that comes in pieces.
pub(crate) struct Block {
    pub(crate) value: Value,
    /// The pieces of a JSON text.
    pub(crate) json: String,
}

/// What has been understood of a reply so far.
#[derive(Default)]
pub(crate) struct Reply {
    text: String,
    said: String,
    calls: BTreeMap<u64, ToolCall>,
    blocks: BTreeMap<u64, Block>,
    searched: Vec<ChatEvent>,
    /// Searches that the turn before asked for: identifier and words.
    waiting: Vec<(String, String)>,
    reason: Option<FinishReason>,
    usage: Option<Usage>,
    ended: bool,
}

impl Reply {
    pub(crate) fn text(&mut self, text: &str) {
        self.text.push_str(text);
        self.said.push_str(text);
    }

    /// The call at this place, to be completed as its pieces come.
    pub(crate) fn call(&mut self, place: u64) -> Result<&mut ToolCall, ProviderError> {
        if self.calls.len() >= MAX_BLOCKS {
            return Err(ProviderError::Protocol("too many tool calls"));
        }
        Ok(self.calls.entry(place).or_insert_with(|| ToolCall {
            id: format!("{UNNAMED}{place}"),
            name: String::new(),
            input: String::new(),
        }))
    }

    pub(crate) fn calls_so_far(&self) -> u64 {
        self.calls.len() as u64
    }

    /// Opens a part of the reply in the provider's own format.
    pub(crate) fn open_block(&mut self, place: u64, value: Value) -> Result<(), ProviderError> {
        if self.blocks.len() >= MAX_BLOCKS {
            return Err(ProviderError::Protocol("too many parts in a reply"));
        }
        let json = String::new();
        self.blocks.insert(place, Block { value, json });
        Ok(())
    }

    pub(crate) fn block(&mut self, place: u64) -> Option<&mut Block> {
        self.blocks.get_mut(&place)
    }

    pub(crate) fn drop_block(&mut self, place: u64) {
        self.blocks.remove(&place);
    }

    pub(crate) fn blocks(&self) -> impl Iterator<Item = &Value> {
        self.blocks.values().map(|block| &block.value)
    }

    pub(crate) fn blocks_so_far(&self) -> u64 {
        self.blocks.len() as u64
    }

    /// The words of a search that the turn before asked for.
    pub(crate) fn waiting(&self, id: &str) -> Option<&str> {
        let found = self.waiting.iter().find(|(known, _)| known == id);
        found.map(|(_, query)| query.as_str())
    }

    pub(crate) fn searched(&mut self, event: ChatEvent) {
        self.searched.push(event);
    }

    /// The model stopped. More events may follow, such as usage. A refusal
    /// is not replaced by the ordinary stop that comes after it.
    pub(crate) fn stopped(&mut self, reason: FinishReason) {
        if self.reason != Some(FinishReason::Refused) {
            self.reason = Some(reason);
        }
    }

    pub(crate) fn usage(&mut self) -> &mut Usage {
        self.usage.get_or_insert_default()
    }

    /// The provider said that nothing follows.
    pub(crate) fn ended(&mut self) {
        self.ended = true;
    }

    /// What can already be given to the reader.
    fn take(&mut self) -> impl Iterator<Item = ChatEvent> {
        let text = (!self.text.is_empty()).then(|| ChatEvent::Text(std::mem::take(&mut self.text)));
        text.into_iter().chain(std::mem::take(&mut self.searched))
    }

    /// The end of the reply. Some servers say that the reply is complete when
    /// the model in fact waits for a tool.
    fn done(&mut self, reason: FinishReason) -> Vec<ChatEvent> {
        let asked = matches!(reason, FinishReason::Complete | FinishReason::Tools)
            && !self.calls.is_empty();
        let reason = match reason {
            _ if asked => FinishReason::Tools,
            FinishReason::Tools => FinishReason::Other,
            FinishReason::Paused if self.blocks.is_empty() => FinishReason::Other,
            reason => reason,
        };
        let done = ChatEvent::Done {
            reason,
            usage: self.usage,
        };
        if !asked && reason != FinishReason::Paused {
            return vec![done];
        }
        let said = SafeText::assume_already_anonymized(std::mem::take(&mut self.said));
        let blocks = std::mem::take(&mut self.blocks).into_values();
        let turn = Turn {
            calls: std::mem::take(&mut self.calls).into_values().collect(),
            trace: Trace(blocks.map(|block| block.value).collect()),
            ..Turn::assistant(said)
        };
        vec![ChatEvent::Asked(turn), done]
    }
}

/// Turns the bytes of one reply into [`Reply`] updates.
pub(crate) trait Decoder: Send + 'static {
    /// What is known before the first byte.
    fn start(&mut self) -> Reply {
        Reply::default()
    }

    fn push(&mut self, chunk: &[u8], reply: &mut Reply) -> Result<(), ProviderError>;
}

/// Reads one JSON event of a provider.
pub(crate) type Dialect = fn(&Value, &mut Reply) -> Result<(), ProviderError>;

pub(crate) struct SseDecoder {
    parser: SseParser,
    dialect: Dialect,
    secret: Option<Secret>,
    waiting: Vec<(String, String)>,
}

impl SseDecoder {
    /// `secret` is removed from any error message found in the stream.
    pub(crate) fn new(dialect: Dialect, secret: Option<Secret>) -> Self {
        Self {
            parser: SseParser::default(),
            dialect,
            secret,
            waiting: Vec::new(),
        }
    }

    /// See [`Reply::waiting`].
    pub(crate) fn waiting(self, waiting: Vec<(String, String)>) -> Self {
        Self { waiting, ..self }
    }
}

impl Decoder for SseDecoder {
    fn start(&mut self) -> Reply {
        Reply {
            waiting: std::mem::take(&mut self.waiting),
            ..Reply::default()
        }
    }

    fn push(&mut self, chunk: &[u8], reply: &mut Reply) -> Result<(), ProviderError> {
        for event in self.parser.push(chunk)? {
            if reply.ended {
                break;
            }
            if event.trim() == "[DONE]" {
                reply.ended();
                break;
            }
            let data: Value = serde_json::from_str(&event)
                .map_err(|_| ProviderError::Protocol("event is not JSON"))?;
            if let Some(error) = data.get("error").filter(|e| !e.is_null()) {
                let status = error.get("code").and_then(Value::as_u64);
                let status = status.and_then(|s| u16::try_from(s).ok()).unwrap_or(200);
                let secrets: Vec<&str> = self.secret.iter().map(Secret::expose).collect();
                return Err(ProviderError::from_reply(
                    status,
                    None,
                    None,
                    event.as_bytes(),
                    &secrets,
                ));
            }
            (self.dialect)(&data, reply)?;
        }
        Ok(())
    }
}

struct State<D> {
    response: reqwest::Response,
    decoder: D,
    reply: Reply,
    ready: VecDeque<Result<ChatEvent, ProviderError>>,
    over: bool,
}

/// Streams a reply. `idle` bounds the silence between two chunks, so a stalled
/// provider cannot hold a chat open for ever.
pub(crate) fn chat_stream(
    response: reqwest::Response,
    mut decoder: impl Decoder,
    idle: Duration,
) -> ChatStream {
    let state = State {
        reply: decoder.start(),
        response,
        decoder,
        ready: VecDeque::new(),
        over: false,
    };
    Box::pin(stream::unfold(state, move |mut state| async move {
        loop {
            if let Some(item) = state.ready.pop_front() {
                return Some((item, state));
            }
            if state.over {
                return None;
            }
            state.read(idle).await;
        }
    }))
}

impl<D: Decoder> State<D> {
    async fn read(&mut self, idle: Duration) {
        let result = match tokio::time::timeout(idle, self.response.chunk()).await {
            Ok(Ok(Some(chunk))) => self.decoder.push(&chunk, &mut self.reply),
            // Several providers end a reply by closing the connection.
            Ok(Ok(None)) | Ok(Err(_)) => Err(ProviderError::Interrupted),
            Err(_) => Err(ProviderError::Timeout),
        };
        // Text received before a failure is still delivered.
        self.ready.extend(self.reply.take().map(Ok));
        let end = match (result, self.reply.reason) {
            (Ok(()), _) if !self.reply.ended => return,
            (Ok(()), reason) => Ok(self.reply.done(reason.unwrap_or(FinishReason::Complete))),
            (Err(ProviderError::Interrupted | ProviderError::Timeout), Some(reason)) => {
                Ok(self.reply.done(reason))
            }
            (Err(error), _) => Err(error),
        };
        match end {
            Ok(events) => self.ready.extend(events.into_iter().map(Ok)),
            Err(error) => self.ready.push_back(Err(error)),
        }
        self.over = true;
    }
}
