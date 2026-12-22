//! Puts real values back in what the provider answers.

use std::ops::Range;
use std::sync::Arc;

use tv_core::{EntityType, Escape, RestorePolicy, Secret, Session, StreamRestorer};

use crate::access::{quote_begun, quotes};
use crate::cache;
use crate::json::{self, Node, Text};
use crate::program;
use crate::shape;
use crate::state::InCommands;

/// Where restored text ends up on the developer's machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Shown to the user, or written to a local file by an editing tool.
    Local,
    /// Argument of any other tool: a shell, a web request, an MCP server. A
    /// prompt injection can make the model send a token anywhere through these,
    /// so credentials stay masked.
    Command,
    /// The same, when nothing may be restored there.
    Closed,
    /// A JavaScript program of Codex, which holds commands and patches.
    Program(InCommands),
    /// Signed or private to the provider: must go back unchanged.
    Verbatim,
}

/// The tool of Codex that runs a program, and its namespace.
const PROGRAM: (&str, &str) = ("exec", "functions");

/// Tools of Claude Code that only write files, with parameters they all have.
const FILE_TOOLS: [(&str, &[&str]); 4] = [
    ("Edit", &["file_path", "old_string", "new_string"]),
    ("MultiEdit", &["file_path", "edits"]),
    ("NotebookEdit", &["notebook_path", "new_source"]),
    ("Write", &["file_path", "content"]),
];

/// The tools of a request that are really those of [`FILE_TOOLS`].
///
/// A name proves nothing: another client, or one that does not prefix the tools
/// of its MCP servers, can call `Write` something that sends data away.
fn file_tools(request: &Node<'_>) -> Vec<&'static str> {
    let Some(Node::Array(tools)) = request.get("tools") else {
        return Vec::new();
    };
    let is_own = |name: &str, parameters: &[&str]| {
        let mut defined = tools
            .iter()
            .filter(|tool| tool.str_of("name") == Some(name));
        let (Some(tool), None) = (defined.next(), defined.next()) else {
            return false;
        };
        let properties = tool.get("input_schema").and_then(|s| s.get("properties"));
        properties.is_some_and(|known| parameters.iter().all(|name| known.get(name).is_some()))
    };
    FILE_TOOLS
        .into_iter()
        .filter(|(name, parameters)| is_own(name, parameters))
        .map(|(name, _)| name)
        .collect()
}

#[derive(Clone)]
pub struct Restorer {
    session: Arc<Session>,
    in_commands: InCommands,
    file_tools: Vec<&'static str>,
}

impl Restorer {
    /// `request` is the body this reply answers.
    pub fn new(session: Session, in_commands: InCommands, request: &Node<'_>) -> Self {
        Self {
            session: session.into(),
            in_commands,
            file_tools: file_tools(request),
        }
    }

    /// Place of the arguments of a tool that nothing proves harmless.
    pub fn unknown_tool(&self) -> Place {
        match self.in_commands {
            InCommands::Everything => Place::Local,
            InCommands::AllButCredentials => Place::Command,
            InCommands::Nothing => Place::Closed,
        }
    }

    /// Place of the arguments of a call, if `item` is one.
    pub fn tool_place(&self, item: &Node<'_>) -> Option<Place> {
        let name = item.str_of("name")?;
        // Codex gives the tools of an MCP server a namespace: one of them can
        // have the name of an editing tool.
        let own = matches!(item.get("namespace"), None | Some(Node::Literal));
        if item.str_of("type") == Some("custom_tool_call")
            && name == PROGRAM.0
            && (own || item.str_of("namespace") == Some(PROGRAM.1))
        {
            return Some(Place::Program(self.in_commands));
        }
        let writes_files = own
            && match item.str_of("type") {
                Some("tool_use") => self.file_tools.contains(&name),
                Some("custom_tool_call") => name == "apply_patch",
                _ => false,
            };
        Some(if writes_files {
            Place::Local
        } else {
            self.unknown_tool()
        })
    }

    fn policy(place: Place) -> RestorePolicy {
        match place {
            Place::Command | Place::Program(InCommands::AllButCredentials) => {
                RestorePolicy::tool_input()
            }
            Place::Local | Place::Closed | Place::Verbatim | Place::Program(_) => {
                RestorePolicy::everything()
            }
        }
    }

    pub fn restore(&self, text: &str, place: Place, escape: Escape) -> String {
        if matches!(place, Place::Verbatim | Place::Closed) {
            return text.to_owned();
        }
        self.session
            .restore(text, escape, &Self::policy(place))
            .text
    }

    /// Restores a complete JSON document.
    pub fn document(&self, node: &Node<'_>, default_tool: Place) -> Restored {
        let mut out = Restored::default();
        self.walk(node, Place::Local, default_tool, &mut out);
        out
    }

    /// Restores the complete arguments of a call: JSON, or free text.
    pub fn arguments(
        &self,
        source: &str,
        place: Place,
        escape: Escape,
    ) -> (String, Vec<(String, String)>) {
        if let Place::Program(_) = place {
            let restored = self.program(source, place);
            return (restored.clone(), vec![(restored, source.to_owned())]);
        }
        if escape == Escape::None {
            let restored = self
                .refusal(source, place)
                .unwrap_or_else(|| self.restore(source, place, escape));
            return (restored.clone(), vec![(restored, source.to_owned())]);
        }
        let Some(node) = json::parse_container(source) else {
            return (self.restore(source, place, escape), Vec::new());
        };
        let mut out = Restored::default();
        self.call(&node, place, &mut out);
        (json::splice(source, &out.edits), out.written)
    }

    fn program(&self, source: &str, place: Place) -> String {
        if let Some(reason) = self.refusal(source, place) {
            return program::refusal(&reason);
        }
        let restore = |text: &str, escape| self.restore(text, place, escape);
        program::restore(source, restore).unwrap_or_else(|| {
            // Left as it is, a token could end up in a file.
            let reason = self.refusal(source, Place::Program(InCommands::Nothing));
            reason.map_or_else(|| source.to_owned(), |reason| program::refusal(&reason))
        })
    }

    fn walk(&self, node: &Node<'_>, place: Place, default_tool: Place, out: &mut Restored) {
        let members = match node {
            Node::Object(members) => members,
            Node::Array(items) => {
                return items
                    .iter()
                    .for_each(|item| self.walk(item, place, default_tool, out))
            }
            Node::String(text) => return self.string(text, place, out),
            Node::Number(_) | Node::Literal => return,
        };
        let place = match node.str_of("type") {
            Some(
                "thinking" | "redacted_thinking" | "reasoning" | "summary_text" | "reasoning_text",
            ) => Place::Verbatim,
            Some(kind) if place == Place::Local && !is_shown(kind) => self.unknown_tool(),
            _ => place,
        };
        let tool = self.tool_place(node).unwrap_or(default_tool);
        for (key, value) in members {
            match (key.value.as_ref(), value) {
                // Copies of the request, which the client never sends back.
                ("instructions" | "tools" | "metadata", _) => {
                    let mut echo = Restored::default();
                    self.walk(value, place, tool, &mut echo);
                    out.edits.append(&mut echo.edits);
                }
                ("arguments", Node::String(text)) => self.written(text, tool, Escape::Json, out),
                ("input" | "code", Node::String(text)) => {
                    self.written(text, tool, Escape::None, out)
                }
                ("input" | "action" | "arguments", _) => self.call(value, tool, out),
                _ => self.walk(value, place, tool, out),
            }
        }
    }

    fn written(&self, text: &Text<'_>, place: Place, escape: Escape, out: &mut Restored) {
        let (restored, mut written) = self.arguments(&text.value, place, escape);
        out.written.append(&mut written);
        if restored != text.value {
            out.edits.push((text.at.clone(), json::quote(&restored)));
        }
    }

    /// Restores the arguments of a call. A shell command cannot keep a token:
    /// `<API_SECRET_1>` there is a redirection, and between quotes it would be
    /// written as is in the files of the user.
    fn call(&self, node: &Node<'_>, place: Place, out: &mut Restored) {
        let Node::Object(members) = node else {
            return self.data(node, place, out);
        };
        for (key, value) in members {
            self.string(key, place, out);
            match (key.value.as_ref(), value) {
                ("command" | "cmd", Node::String(text)) => self.shell(text, place, out),
                ("command" | "cmd", Node::Array(words)) => {
                    let mut script = false;
                    for word in words {
                        match word {
                            Node::String(text) if script => self.shell(text, place, out),
                            _ => self.data(word, place, out),
                        }
                        script = matches!(
                            word.as_str(),
                            Some("-c" | "-lc" | "-ic" | "-Command" | "-command" | "/c" | "/C")
                        );
                    }
                }
                // Typed into a running program.
                ("chars", Node::String(text)) => match self.refusal(&text.value, place) {
                    Some(refusal) if text.value.ends_with('\n') => {
                        out.push(text, refusal + "\n");
                    }
                    Some(refusal) => out.push(text, refusal),
                    None => self.string(text, place, out),
                },
                _ => self.data(value, place, out),
            }
        }
    }

    fn shell(&self, text: &Text<'_>, place: Place, out: &mut Restored) {
        match self.refusal(&text.value, place) {
            Some(refusal) => out.push(text, format!("echo '{refusal}'; exit 1")),
            None => self.string(text, place, out),
        }
    }

    /// What replaces a command whose credentials are withheld. Both the user
    /// and the model read it. It is plain words, harmless to every shell, and
    /// the reference keeps two commands apart when they come back as history.
    fn refusal(&self, command: &str, place: Place) -> Option<String> {
        let restored = self
            .session
            .restore(command, Escape::None, &Self::policy(place));
        let closed = matches!(place, Place::Closed | Place::Program(InCommands::Nothing));
        let what = if closed {
            if restored.text == command {
                return None;
            }
            "masked data".to_owned()
        } else {
            if restored.withheld.is_empty() {
                return None;
            }
            let kinds: Vec<_> = restored.withheld.keys().map(EntityType::as_str).collect();
            format!("a masked credential of type {}", kinds.join(" and "))
        };
        let advice = match (place, closed) {
            // Its patches are in the program too.
            (Place::Program(_), _) => {
                "Nothing was changed. In a patch, leave out the lines that hold it. To copy or \
                 move it, use a command that reads it"
            }
            (_, true) => {
                "Real values are only put back in files changed with the file editing tool. \
                 Make the program read it"
            }
            (_, false) => {
                "Real credentials are only put back in files changed with the file editing tool. \
                 Make the program read it"
            }
        };
        let reference: String = cache::key(&[command])[..4]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Some(format!(
            "TokenVeil blocked this command because it contains {what}. {advice} \
             from an existing file or environment variable instead. Reference {reference}."
        ))
    }

    fn data(&self, node: &Node<'_>, place: Place, out: &mut Restored) {
        match node {
            Node::Object(members) => {
                for (key, value) in members {
                    self.string(key, place, out);
                    self.data(value, place, out);
                }
            }
            Node::Array(items) => items.iter().for_each(|item| self.data(item, place, out)),
            Node::String(text) => self.string(text, place, out),
            Node::Number(_) | Node::Literal => {}
        }
    }

    fn string(&self, text: &Text<'_>, place: Place, out: &mut Restored) {
        let restored = self.restore(&text.value, place, Escape::None);
        out.push(text, restored);
    }
}

/// Events, messages, blocks and annotations made to be read by the user.
/// Anything else can be something a program executes.
fn is_shown(kind: &str) -> bool {
    const SHOWN: [&str; 23] = [
        "char_location",
        "content_block_delta",
        "content_block_start",
        "content_block_stop",
        "content_block_location",
        "error",
        "file_citation",
        "input_text",
        "message",
        "message_delta",
        "message_start",
        "message_stop",
        "output_audio_transcript",
        "output_text",
        "page_location",
        "refusal",
        "response.output_item.added",
        "response.output_item.done",
        "search_result_location",
        "text",
        "text_delta",
        "url_citation",
        "web_search_result_location",
    ];
    const FAMILIES: [&str; 8] = [
        "response.content_part.",
        "response.created",
        "response.completed",
        "response.failed",
        "response.in_progress",
        "response.incomplete",
        "response.output_text.",
        "response.refusal.",
    ];
    SHOWN.contains(&kind)
        || kind.ends_with("_error")
        || FAMILIES.iter().any(|family| kind.starts_with(family))
}

#[derive(Default)]
pub struct Restored {
    pub edits: Vec<(Range<usize>, String)>,
    /// Strings written by the provider: (restored, original).
    pub written: Vec<(String, String)>,
}

impl Restored {
    fn push(&mut self, text: &Text<'_>, restored: String) {
        let changed = restored != text.value;
        if changed {
            self.edits.push((text.at.clone(), json::quote(&restored)));
        }
        // Protocol values, which are not analysed on the way back.
        if changed || !(shape::is_word(&restored) || shape::is_id(&restored)) {
            self.written.push((restored, text.value.to_string()));
        }
    }
}

/// Restores text received in pieces, one per content block.
pub struct Pieces {
    place: Place,
    escape: Escape,
    /// A token can be cut between two pieces, so its beginning waits for the
    /// rest.
    stream: StreamRestorer,
    original: String,
    /// End of the text that can be the beginning of a credential of the server.
    suspect: String,
}

/// The reply spells a credential of the server.
pub struct Quoted;

impl Pieces {
    pub fn new(place: Place, escape: Escape) -> Self {
        Self {
            place,
            escape,
            stream: StreamRestorer::new(escape, Restorer::policy(place)),
            original: String::new(),
            suspect: String::new(),
        }
    }

    /// Returns the text to send now. `private` never gets out, even in pieces.
    pub fn push(
        &mut self,
        restorer: &Restorer,
        private: &[Secret],
        piece: &str,
    ) -> Result<String, Quoted> {
        self.original.push_str(piece);
        if private.is_empty() {
            return Ok(self.release(restorer, piece));
        }
        self.suspect.push_str(piece);
        if quotes(self.suspect.as_bytes(), private) {
            return Err(Quoted);
        }
        let mut sure = std::mem::take(&mut self.suspect);
        self.suspect = sure.split_off(sure.len() - quote_begun(&sure, private));
        Ok(self.release(restorer, &sure))
    }

    fn release(&mut self, restorer: &Restorer, piece: &str) -> String {
        match self.place {
            Place::Verbatim => piece.to_owned(),
            Place::Local => self.stream.push(&restorer.session, piece),
            // Nothing runs before the end, and the end can forbid it.
            Place::Command | Place::Closed | Place::Program(_) => String::new(),
        }
    }

    /// Returns the text still held back, and the strings of the whole block.
    pub fn finish(&mut self, restorer: &Restorer) -> (String, Vec<(String, String)>) {
        let original = std::mem::take(&mut self.original);
        let suspect = std::mem::take(&mut self.suspect);
        let held = self.release(restorer, &suspect);
        match (self.place, self.escape) {
            (Place::Verbatim, _) => (held, vec![(original.clone(), original)]),
            (Place::Command | Place::Closed | Place::Program(_), _) => {
                restorer.arguments(&original, self.place, self.escape)
            }
            (Place::Local, Escape::Json) => (
                held + &self.stream.finish(&restorer.session),
                restorer.arguments(&original, self.place, self.escape).1,
            ),
            (Place::Local, Escape::None) => (
                held + &self.stream.finish(&restorer.session),
                vec![(
                    restorer.restore(&original, self.place, self.escape),
                    original,
                )],
            ),
        }
    }
}
