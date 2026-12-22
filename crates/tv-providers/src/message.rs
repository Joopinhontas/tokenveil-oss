use std::fmt;

use serde_json::Value;
use tv_core::Anonymized;

use crate::ProviderError;

/// Text that is allowed to leave the network.
///
/// It is built from the output of the anonymiser. The other constructors are
/// named so that a mistake stands out in review.
#[derive(Clone, PartialEq, Eq)]
pub struct SafeText(String);

impl SafeText {
    /// Wraps text that was anonymised earlier, such as stored history or a
    /// provider's own reply before restoration. The caller answers for it.
    pub fn assume_already_anonymized(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// Wraps text written in the source code, such as a system prompt. The
    /// `'static` bound keeps user input out.
    pub fn from_source_code(text: &'static str) -> Self {
        Self(text.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<Anonymized> for SafeText {
    fn from(value: Anonymized) -> Self {
        Self(value.text)
    }
}

impl fmt::Debug for SafeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SafeText({} bytes)", self.0.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// Something the model may ask for while it answers.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: SafeText,
    /// The JSON schema of what the model has to give.
    pub input: Value,
}

/// What the model asks of one tool.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// A JSON text, as the model wrote it: still anonymised, and nothing says
    /// that it follows the schema.
    pub input: String,
}

impl fmt::Debug for ToolCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ToolCall({}, {} bytes)", self.name, self.input.len())
    }
}

/// What a tool answers to one [`ToolCall`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolAnswer {
    pub id: String,
    pub name: String,
    pub text: SafeText,
    pub failed: bool,
}

/// What the model wrote before it asked for a tool, in the provider's own
/// format: hidden reasoning is signed and has to go back as it came. Only of
/// use to the same provider, within the same reply.
#[derive(Clone, Default, PartialEq)]
pub struct Trace(pub(crate) Vec<Value>);

impl fmt::Debug for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Trace({} blocks)", self.0.len())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub role: Role,
    pub text: SafeText,
    /// Only in a turn of the model.
    pub calls: Vec<ToolCall>,
    /// Only in a turn of the user, before its text.
    pub answers: Vec<ToolAnswer>,
    pub trace: Trace,
}

impl Turn {
    pub fn user(text: SafeText) -> Self {
        Self::new(Role::User, text)
    }

    pub fn assistant(text: SafeText) -> Self {
        Self::new(Role::Assistant, text)
    }

    /// What the tools answered to the calls of the turn before.
    pub fn answers(answers: Vec<ToolAnswer>) -> Self {
        Self {
            answers,
            ..Self::new(Role::User, SafeText(String::new()))
        }
    }

    fn new(role: Role, text: SafeText) -> Self {
        Self {
            role,
            text,
            calls: Vec::new(),
            answers: Vec::new(),
            trace: Trace::default(),
        }
    }

    pub(crate) fn says_something(&self) -> bool {
        !self.text.0.trim().is_empty()
    }

    fn is_blank(&self) -> bool {
        !self.says_something()
            && self.calls.is_empty()
            && self.answers.is_empty()
            && self.trace.0.is_empty()
    }

    fn join(&mut self, next: Self) {
        if self.says_something() && next.says_something() {
            self.text.0.push_str("\n\n");
        }
        self.text.0.push_str(&next.text.0);
        self.calls.extend(next.calls);
        self.answers.extend(next.answers);
        self.trace.0.extend(next.trace.0);
    }
}

/// A conversation ready to send: turns alternate and start with the user. They
/// end with the user too, unless the model was paused and has to go on.
#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub(crate) model: String,
    pub(crate) system: Option<SafeText>,
    pub(crate) turns: Vec<Turn>,
    pub(crate) tools: Vec<Tool>,
    /// Searches that the provider may make by itself, 0 for none.
    pub(crate) searches: usize,
}

impl ChatRequest {
    /// Blank turns are dropped and consecutive turns of one role are joined,
    /// because several providers refuse a conversation that does not alternate
    /// (a failed reply leaves two user turns in a row).
    pub fn new(
        model: impl Into<String>,
        system: Option<SafeText>,
        turns: Vec<Turn>,
    ) -> Result<Self, ProviderError> {
        let model = model.into();
        if model.trim().is_empty() {
            return Err(ProviderError::InvalidRequest("no model selected"));
        }
        let mut joined: Vec<Turn> = Vec::with_capacity(turns.len());
        for turn in turns {
            if turn.is_blank() {
                continue;
            }
            match joined.last_mut() {
                Some(last) if last.role == turn.role => last.join(turn),
                _ => joined.push(turn),
            }
        }
        let user = |turn: Option<&Turn>| turn.is_some_and(|t| t.role == Role::User);
        let paused = joined
            .last()
            .is_some_and(|turn| turn.calls.is_empty() && !turn.trace.0.is_empty());
        if !user(joined.first()) || !(user(joined.last()) || paused) {
            return Err(ProviderError::InvalidRequest(
                "a conversation must start and end with a user message",
            ));
        }
        Ok(Self {
            model,
            system: system.filter(|s| !s.0.trim().is_empty()),
            turns: joined,
            tools: Vec::new(),
            searches: 0,
        })
    }

    /// Offers these tools to the model. Not every model knows how to use one:
    /// see [`crate::ProviderKind::uses_tools`].
    pub fn with_tools(mut self, tools: Vec<Tool>) -> Self {
        self.tools = tools;
        self
    }

    /// Lets the provider search the web itself, under its own contract. Only
    /// where [`crate::ProviderKind::searches_the_web`] says so.
    /// `most` bounds the searches of this request, with a provider that can.
    pub fn with_provider_search(mut self, most: usize) -> Self {
        self.searches = most;
        self
    }

    /// The shortest useful conversation, to check an account.
    pub(crate) fn ping(model: &str) -> Self {
        Self {
            model: model.to_owned(),
            system: None,
            turns: vec![Turn::user(SafeText::from_source_code("ping"))],
            tools: Vec::new(),
            searches: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    Complete,
    /// Cut by a token limit: the reply is incomplete.
    Length,
    /// Stopped by the provider's safety filter.
    Refused,
    /// The model waits for the answers to its calls.
    Tools,
    /// The provider cut a long turn of its own tools: sent back as it is, the
    /// model goes on.
    Paused,
    Other,
}

/// Tokens the provider counted, in one layout for every provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Every input token, including the cached ones.
    pub input: u64,
    /// Every generated token, including hidden reasoning.
    pub output: u64,
    /// The part of `input` read from the provider's cache, usually cheaper.
    pub cached: u64,
}

/// A page found by a web search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSource {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    /// The next piece of the reply, still anonymised.
    Text(String),
    /// The provider searched the web by itself.
    Searched {
        query: String,
        sources: Vec<WebSource>,
        failed: bool,
    },
    /// The whole turn of the model, to be sent back with the answers to its
    /// calls. Comes right before a [`FinishReason::Tools`] or
    /// [`FinishReason::Paused`].
    Asked(Turn),
    Done {
        reason: FinishReason,
        /// Missing when the provider does not report it, as some self-hosted
        /// servers do.
        usage: Option<Usage>,
    },
}
