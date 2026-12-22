//! Restores a streamed reply event by event, without waiting for its end.

use std::collections::HashMap;

use tv_core::{Escape, Secret};

use crate::inbound::{Pieces, Place, Quoted, Restorer};
use crate::json::{self, Node, Text};
use crate::sse::{Event, Frame};
use crate::usage::Tokens;

/// Strings written by the provider, as (restored, original).
type Written = Vec<(String, String)>;

pub struct StreamRestorer {
    restorer: Restorer,
    /// Credentials of the server, which the reply must not spell.
    private: Vec<Secret>,
    /// Content blocks being written, in order of appearance.
    open: Vec<(String, Block)>,
    /// Destination of the tool calls announced so far, by block.
    tools: HashMap<String, Place>,
    pub tokens: Tokens,
}

struct Block {
    pieces: Pieces,
    last: Option<Template>,
}

/// Data of the last event of a block, able to carry what was still held back
/// when the block ends.
struct Template {
    frame: Frame,
    before: String,
    after: String,
}

impl Template {
    fn with(&self, text: &str) -> Vec<u8> {
        let data = [&self.before, json::quote(text).as_str(), &self.after].concat();
        self.frame.with_data(&data)
    }
}

/// A piece of text inside an event.
struct Delta<'n, 'a> {
    block: String,
    text: &'n Text<'a>,
    place: Place,
    escape: Escape,
}

impl StreamRestorer {
    pub fn new(restorer: Restorer, private: Vec<Secret>) -> Self {
        Self {
            restorer,
            private,
            open: Vec::new(),
            tools: HashMap::new(),
            tokens: Tokens::default(),
        }
    }

    /// Returns the bytes to send now for this event.
    pub fn event(&mut self, event: Event, written: &mut Written) -> Result<Vec<u8>, Quoted> {
        let Some(data) = event.data() else {
            return Ok(event.into_raw());
        };
        let Ok(node) = json::parse(&data) else {
            // `[DONE]`, or not JSON: nothing to restore, but the end of the
            // conversation must not overtake held text.
            let mut out = self.close("", &[], written);
            out.extend(event.into_raw());
            return Ok(out);
        };

        self.tokens.read(&node);
        self.announce(&node);
        let deltas = self.deltas(&node);
        let ended = ended(&node);
        let mut out = match &ended {
            Some(ended) => self.close(ended, &deltas, written),
            None => Vec::new(),
        };
        if deltas.is_empty() {
            let tool = self.tool_of(&block_of(&node));
            let mut restored = self.restorer.document(&node, tool);
            written.append(&mut restored.written);
            if restored.edits.is_empty() {
                out.extend(event.into_raw());
            } else {
                out.extend(event.with_data(&json::splice(&data, &restored.edits)));
            }
            return Ok(out);
        }

        let mut edits = Vec::new();
        for (i, delta) in deltas.iter().enumerate() {
            let last = template(event.frame(), &data, &deltas, i);
            let at = match self.open.iter().position(|(id, _)| *id == delta.block) {
                Some(at) => at,
                None => {
                    self.open.push((delta.block.clone(), Block::new(delta)));
                    self.open.len() - 1
                }
            };
            let block = &mut self.open[at].1;
            block.last = Some(last);
            let mut restored =
                block
                    .pieces
                    .push(&self.restorer, &self.private, &delta.text.value)?;
            if ended.as_ref().is_some_and(|e| delta.block.starts_with(e)) {
                let (tail, mut strings) = block.pieces.finish(&self.restorer);
                restored += &tail;
                written.append(&mut strings);
            }
            if restored != delta.text.value {
                edits.push((delta.text.at.clone(), json::quote(&restored)));
            }
        }
        if edits.is_empty() {
            out.extend(event.into_raw());
        } else {
            out.extend(event.with_data(&json::splice(&data, &edits)));
        }
        Ok(out)
    }

    /// Returns what is still held back when the stream stops.
    pub fn finish(&mut self, written: &mut Written) -> Vec<u8> {
        self.close("", &[], written)
    }

    /// Ends every block whose name starts with `prefix`, except those the
    /// current event still adds to, and returns what they held back.
    fn close(&mut self, prefix: &str, alive: &[Delta<'_, '_>], written: &mut Written) -> Vec<u8> {
        let mut out = Vec::new();
        let (ended, open) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|(id, _)| id.starts_with(prefix) && alive.iter().all(|d| d.block != *id));
        self.open = open;
        for (_, mut block) in ended {
            let (tail, mut strings) = block.pieces.finish(&self.restorer);
            written.append(&mut strings);
            if let Some(last) = block.last.filter(|_| !tail.is_empty()) {
                out.extend(last.with(&tail));
            }
        }
        out
    }

    /// Learns the name of a tool call before its arguments arrive.
    fn announce(&mut self, node: &Node<'_>) {
        let item = node.get("content_block").or_else(|| node.get("item"));
        if let Some(place) = item.and_then(|item| self.restorer.tool_place(item)) {
            self.tools.insert(block_of(node), place);
        }
    }

    fn tool_of(&self, block: &str) -> Place {
        self.tools
            .get(block)
            .copied()
            .unwrap_or_else(|| self.restorer.unknown_tool())
    }

    fn deltas<'n, 'a>(&self, node: &'n Node<'a>) -> Vec<Delta<'n, 'a>> {
        let kind = node.str_of("type").unwrap_or_default();
        let single = |block: String, text: Option<&'n Text<'a>>, (place, escape)| {
            text.map(|text| Delta {
                block,
                text,
                place,
                escape,
            })
            .into_iter()
            .collect()
        };
        if kind == "content_block_delta" {
            let block = block_of(node);
            let delta = node.get("delta");
            let part = |key| delta.and_then(|d| string(d, key));
            let tool = self.tool_of(&block);
            return match delta.and_then(|d| d.str_of("type")) {
                Some("text_delta") => single(block, part("text"), (Place::Local, Escape::None)),
                Some("input_json_delta") => {
                    single(block, part("partial_json"), (tool, Escape::Json))
                }
                Some("thinking_delta") => {
                    single(block, part("thinking"), (Place::Verbatim, Escape::None))
                }
                Some("signature_delta") => single(
                    format!("{block}signature"),
                    part("signature"),
                    (Place::Verbatim, Escape::None),
                ),
                _ => Vec::new(),
            };
        }
        if let Some(family) = kind.strip_suffix(".delta") {
            let block = block_of(node);
            let tool = self.tool_of(&block);
            let how = match family {
                "response.function_call_arguments" | "response.mcp_call_arguments" => {
                    (tool, Escape::Json)
                }
                "response.custom_tool_call_input" | "response.code_interpreter_call_code" => {
                    (tool, Escape::None)
                }
                _ if family.starts_with("response.reasoning") => (Place::Verbatim, Escape::None),
                "response.output_text"
                | "response.refusal"
                | "response.output_audio_transcript" => (Place::Local, Escape::None),
                // A piece of an unknown kind can be the argument of a tool.
                _ => (tool, Escape::None),
            };
            return single(
                format!("{block}{family}{}", part_of(node)),
                string(node, "delta"),
                how,
            );
        }
        self.chat_deltas(node)
    }

    fn chat_deltas<'n, 'a>(&self, node: &'n Node<'a>) -> Vec<Delta<'n, 'a>> {
        let mut deltas = Vec::new();
        for choice in items(node.get("choices")) {
            let Some(Node::Object(members)) = choice.get("delta") else {
                continue;
            };
            for (key, value) in members {
                let key = key.value.as_ref();
                if let (false, Node::String(text)) = (matches!(key, "role" | "name"), value) {
                    deltas.push(Delta {
                        block: format!("{}{key}/", choice_of(choice)),
                        text,
                        place: Place::Local,
                        escape: Escape::None,
                    });
                }
            }
        }
        for (block, call) in chat_calls(node) {
            let arguments = call.get("function").and_then(|f| string(f, "arguments"));
            deltas.extend(arguments.map(|text| Delta {
                text,
                place: self.tool_of(&block),
                escape: Escape::Json,
                block,
            }));
        }
        deltas.sort_by_key(|delta| delta.text.at.start);
        deltas
    }
}

impl Block {
    fn new(delta: &Delta<'_, '_>) -> Self {
        Self {
            pieces: Pieces::new(delta.place, delta.escape),
            last: None,
        }
    }
}

fn template(frame: Frame, data: &str, deltas: &[Delta<'_, '_>], own: usize) -> Template {
    let blank = |deltas: &[Delta<'_, '_>], from: usize| -> Vec<_> {
        deltas
            .iter()
            .map(|d| {
                (
                    d.text.at.start - from..d.text.at.end - from,
                    "\"\"".to_owned(),
                )
            })
            .collect()
    };
    let at = &deltas[own].text.at;
    Template {
        frame,
        before: json::splice(&data[..at.start], &blank(&deltas[..own], 0)),
        after: json::splice(&data[at.end..], &blank(&deltas[own + 1..], at.end)),
    }
}

/// Block that this event ends, if any.
fn ended(node: &Node<'_>) -> Option<String> {
    let kind = node.str_of("type").unwrap_or_default();
    if kind == "content_block_stop" {
        return Some(block_of(node));
    }
    if matches!(
        kind,
        "response.completed" | "response.incomplete" | "response.failed" | "message_stop" | "error"
    ) {
        return Some(String::new());
    }
    if let Some(family) = kind.strip_suffix(".done") {
        let block = block_of(node);
        // `response.output_item.done` ends everything inside the item.
        let inside = family == "response.output_item" || family == "response.content_part";
        return Some(if inside {
            block
        } else {
            format!("{block}{family}{}", part_of(node))
        });
    }
    items(node.get("choices"))
        .iter()
        .find(|choice| choice.str_of("finish_reason").is_some())
        .map(choice_of)
}

/// Name of the content block or output item an event belongs to.
fn block_of(node: &Node<'_>) -> String {
    let index = number(node, "index").or_else(|| number(node, "output_index"));
    format!("{}/", index.unwrap_or_default())
}

fn part_of(node: &Node<'_>) -> String {
    let index = number(node, "content_index").or_else(|| number(node, "summary_index"));
    format!("/{}/", index.unwrap_or_default())
}

fn choice_of(choice: &Node<'_>) -> String {
    format!("choice {}/", number(choice, "index").unwrap_or_default())
}

fn chat_calls<'n, 'a>(node: &'n Node<'a>) -> Vec<(String, &'n Node<'a>)> {
    let mut calls = Vec::new();
    for choice in items(node.get("choices")) {
        for call in items(choice.get("delta").and_then(|d| d.get("tool_calls"))) {
            let index = number(call, "index").unwrap_or_default();
            calls.push((format!("{}tool {index}/", choice_of(choice)), call));
        }
    }
    calls
}

fn items<'n, 'a>(node: Option<&'n Node<'a>>) -> &'n [Node<'a>] {
    match node {
        Some(Node::Array(items)) => items,
        _ => &[],
    }
}

fn string<'n, 'a>(node: &'n Node<'a>, key: &str) -> Option<&'n Text<'a>> {
    match node.get(key) {
        Some(Node::String(text)) => Some(text),
        _ => None,
    }
}

fn number<'n>(node: &'n Node<'_>, key: &str) -> Option<&'n str> {
    match node.get(key) {
        Some(Node::Number(number)) => Some(&number.value),
        _ => None,
    }
}
