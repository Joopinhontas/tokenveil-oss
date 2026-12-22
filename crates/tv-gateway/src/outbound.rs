//! Finds everything to analyse in a request body.
//!
//! The walk knows the Anthropic and OpenAI schemas only to decide what must
//! stay intact. Whatever it does not know is analysed as text.

use std::ops::Range;
use std::slice::Iter;
use std::sync::Arc;

use crate::json::{self, JsonError, Node, Text};
use crate::mask::Sent;
use crate::shape;

/// Who wrote a piece of text, according to its place in the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    Client,
    /// Where the client puts what the model wrote. It can put anything there.
    Model,
    /// Reasoning with its signature, which the provider refuses if one byte
    /// differs from what the model wrote.
    Signed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    Text,
    Number,
    /// Identifies the user: replaced whole, detected or not.
    UserId,
    /// Announced as encrypted, but its shape does not prove it: acceptable only
    /// if the provider wrote it, and sent back as the provider wrote it.
    Blob,
}

/// One string or number to analyse.
pub struct Leaf {
    pub at: Range<usize>,
    pub text: String,
    /// Name of the field, which tells a password from a random word.
    pub label: Option<String>,
    pub origin: Origin,
    pub class: Class,
}

/// Text that the provider needs as it is: a token cannot stand for it, so the
/// request is refused if it holds sensitive data.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fixed {
    pub label: Option<String>,
    pub text: String,
    /// Where it is, for the message of the refusal. Never holds user data.
    pub place: &'static str,
}

pub enum Part {
    Leaf(Leaf),
    Fixed(Fixed),
    /// A string that itself contains JSON, such as tool arguments.
    Nested {
        at: Range<usize>,
        source: String,
        parts: Vec<Part>,
    },
}

#[derive(Default)]
pub struct Plan {
    parts: Vec<Part>,
}

impl Plan {
    pub fn leaves(&self) -> Vec<&Leaf> {
        let mut out = Vec::new();
        visit(&self.parts, &mut |part| {
            if let Part::Leaf(leaf) = part {
                out.push(leaf);
            }
        });
        out
    }

    pub fn fixed(&self) -> Vec<Fixed> {
        let mut out = Vec::new();
        visit(&self.parts, &mut |part| {
            if let Part::Fixed(fixed) = part {
                out.push(fixed.clone());
            }
        });
        out
    }

    /// Writes the new body. `masked` follows the order of [`Plan::leaves`].
    pub fn render(&self, source: &str, masked: &[Arc<Sent>]) -> String {
        render(source, &self.parts, &mut masked.iter())
    }
}

fn visit<'p>(parts: &'p [Part], seen: &mut impl FnMut(&'p Part)) {
    for part in parts {
        seen(part);
        if let Part::Nested { parts, .. } = part {
            visit(parts, seen);
        }
    }
}

fn render(source: &str, parts: &[Part], masked: &mut Iter<'_, Arc<Sent>>) -> String {
    let mut edits = Vec::new();
    for part in parts {
        let (at, old, new) = match part {
            Part::Leaf(leaf) => {
                let Some(new) = masked.next() else { continue };
                (&leaf.at, &leaf.text, new.text.clone())
            }
            Part::Fixed(_) => continue,
            Part::Nested {
                at,
                source: inner,
                parts,
            } => (at, inner, render(inner, parts, masked)),
        };
        if new != *old {
            edits.push((at.clone(), json::quote(&new)));
        }
    }
    json::splice(source, &edits)
}

/// The request holds content that cannot be analysed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("it contains {0}, which cannot be checked for sensitive data")]
pub struct Unscannable(pub &'static str);

pub fn plan(body: &Node<'_>, allow_media: bool) -> Result<Plan, Unscannable> {
    let walk = Walk { allow_media };
    let mut parts = Vec::new();
    let scope = Scope {
        origin: Origin::Client,
        root: true,
        media: false,
        system: false,
    };
    walk.protocol(body, None, scope, &mut parts)?;
    Ok(Plan { parts })
}

/// What a field holds, judging by its name.
enum Field {
    /// Prose, instructions, results. Objects inside follow the protocol.
    Text,
    /// Values of a given shape, which must stay intact.
    Structural(Shape),
    /// Free-form values chosen by the user, the model or a tool.
    Data,
    /// The same, serialised in a string.
    DataString,
    Schema,
    Encrypted,
    ClientMetadata,
    UserId,
    /// Measures and limits.
    Setting,
    Unknown,
}

#[derive(Clone, Copy)]
enum Shape {
    Word,
    Id,
    FileId,
    Model,
    ToolName,
}

impl Shape {
    /// What to check in a value of this shape, or `None` if it has another one.
    fn of(self, value: &str, field: &str) -> Option<Option<Fixed>> {
        let fixed = |label: Option<&str>, place| Fixed {
            label: label.map(str::to_owned),
            text: value.to_owned(),
            place,
        };
        let (matches, fixed) = match self {
            Self::Word => (shape::is_word(value), fixed(Some(field), PROTOCOL)),
            Self::Model if shape::is_public_model(value) => return Some(None),
            Self::Model => (shape::is_model(value), fixed(Some(field), "the model name")),
            Self::ToolName => (shape::is_tool_name(value), fixed(None, NAMES)),
            // Random by nature: the engine would take it for a secret.
            Self::Id => return shape::is_id(value).then_some(None),
            Self::FileId => return shape::is_file_id(value).then_some(None),
        };
        matches.then_some(Some(fixed))
    }
}

const PROTOCOL: &str = "a protocol field";
const NAMES: &str = "the name of a tool, of a parameter or of a field";

fn field(key: &str, owner: &Node<'_>, root: bool) -> Field {
    let kind = owner.str_of("type").unwrap_or_default();
    match key {
        "text" | "content" | "thinking" | "system" | "instructions" | "output" | "messages"
        | "tools" | "description" | "summary" => Field::Text,
        "input" if root => Field::Text,
        "input" | "input_examples" | "action" | "env" => Field::Data,
        "arguments" => Field::DataString,
        "type" | "role" | "status" | "phase" | "object" | "stop_reason" | "finish_reason"
        | "effort" | "ttl" | "scope" | "service_tier" | "speed" | "detail" | "mode" | "display"
        | "keep" | "truncation" | "verbosity" | "include" | "execution" | "tool_choice"
        | "syntax" => Field::Structural(Shape::Word),
        "id"
        | "tool_use_id"
        | "call_id"
        | "tool_call_id"
        | "item_id"
        | "previous_response_id"
        | "prompt_cache_key"
        | "container"
        | "approval_request_id" => Field::Structural(Shape::Id),
        "file_id" => Field::Structural(Shape::FileId),
        "model" => Field::Structural(Shape::Model),
        // In a chat message, the same field can hold the name of a person.
        "name" if owner.get("role").is_none() => Field::Structural(Shape::ToolName),
        "tool_name" | "namespace" | "server_label" | "allowed_tools" => {
            Field::Structural(Shape::ToolName)
        }
        "input_schema" | "parameters" | "schema" | "output_schema" => Field::Schema,
        "signature" => Field::Encrypted,
        "data" if kind == "redacted_thinking" => Field::Encrypted,
        "result" if kind == "image_generation_call" => Field::Encrypted,
        _ if key.starts_with("encrypted_") => Field::Encrypted,
        "client_metadata" => Field::ClientMetadata,
        "user_id" | "user" | "safety_identifier" => Field::UserId,
        "max_tokens"
        | "max_output_tokens"
        | "max_completion_tokens"
        | "budget_tokens"
        | "temperature"
        | "top_p"
        | "top_k"
        | "seed"
        | "total"
        | "value" => Field::Setting,
        _ => Field::Unknown,
    }
}

/// Items of the OpenAI Responses API written by the model.
fn is_model_item(kind: &str) -> bool {
    kind.ends_with("_call") || matches!(kind, "reasoning" | "compaction" | "context_compaction")
}

const MEDIA_FIELDS: [&str; 7] = [
    "source",
    "image_url",
    "input_audio",
    "file",
    "file_data",
    "file_id",
    "file_url",
];

/// Names the content that cannot be analysed, if `node` holds any.
fn media(node: &Node<'_>) -> Option<&'static str> {
    match node.str_of("type").unwrap_or_default() {
        "image" | "input_image" | "image_url" | "computer_screenshot" => return Some("an image"),
        "input_audio" | "audio" => return Some("an audio recording"),
        "video" | "input_video" => return Some("a video"),
        "input_file" | "file" | "container_upload" => return Some("a file"),
        _ => {}
    }
    let filled = |key| matches!(node.get(key), Some(Node::String(_) | Node::Object(_)));
    let plain_source = node
        .get("source")
        .and_then(|source| source.str_of("type"))
        .is_some_and(|kind| matches!(kind, "text" | "content"));
    if matches!(node.get("source"), Some(Node::Object(_))) && !plain_source {
        Some("a document that is not plain text")
    } else if filled("image_url") {
        Some("an image")
    } else if filled("file_data") || filled("file_id") || filled("file_url") {
        Some("a file")
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Scope {
    origin: Origin,
    root: bool,
    /// Inside the source of an image or a file that the administrator allows.
    media: bool,
    /// Directly in the system prompt of the request, which only the client
    /// software writes.
    system: bool,
}

type Parts = Vec<Part>;
type Walked = Result<(), Unscannable>;

struct Walk {
    allow_media: bool,
}

impl Walk {
    fn protocol(
        &self,
        node: &Node<'_>,
        label: Option<&str>,
        scope: Scope,
        parts: &mut Parts,
    ) -> Walked {
        match node {
            Node::Object(members) => {
                let media = media(node);
                if let (Some(what), false) = (media, self.allow_media) {
                    return Err(Unscannable(what));
                }
                let scope = Scope {
                    origin: origin(node, scope.origin),
                    ..scope
                };
                for (key, value) in members {
                    let holds_media = media.is_some() && MEDIA_FIELDS.contains(&key.value.as_ref());
                    let scope = Scope {
                        media: scope.media || holds_media,
                        ..scope
                    };
                    self.member(node, key, value, scope, parts)?;
                }
                Ok(())
            }
            Node::Array(items) => items
                .iter()
                .try_for_each(|item| self.protocol(item, label, scope, parts)),
            // Only the binary content is let through: its name, its address and
            // a document in plain text are analysed.
            Node::String(text) if scope.media && shape::is_media(&text.value) => Ok(()),
            Node::String(text) => {
                push(parts, text, label, scope.origin, Class::Text);
                Ok(())
            }
            Node::Number(number) => {
                push_number(parts, number, label, scope.origin);
                Ok(())
            }
            Node::Literal => Ok(()),
        }
    }

    fn member(
        &self,
        owner: &Node<'_>,
        key: &Text<'_>,
        value: &Node<'_>,
        scope: Scope,
        parts: &mut Parts,
    ) -> Walked {
        let name = key.value.as_ref();
        let Scope { origin, root, .. } = scope;
        // The billing header of Claude Code is the text of a block of the
        // system prompt. With the same shape anywhere else, in a message or in
        // the result of a tool, it is text like any other: left alone there, it
        // would carry up to 320 characters out, unseen.
        let billing =
            scope.system && name == "text" && value.as_str().is_some_and(shape::is_billing_header);
        if billing {
            return Ok(());
        }
        let scope = Scope {
            root: false,
            system: root && name == "system" && matches!(value, Node::Array(_)),
            ..scope
        };
        match (field(name, owner, root), value) {
            (_, Node::String(text)) if name == "thinking" && is_signed(owner) => {
                push(parts, text, None, Origin::Signed, Class::Text);
            }
            (Field::Text, _) => return self.protocol(value, None, scope, parts),
            (Field::Structural(expected), _) => {
                return self.structural(value, (name, expected), scope, parts)
            }
            (Field::DataString, Node::String(text)) => {
                nested(text, Some(name), origin, parts, |node, parts| {
                    data(node, Some(name), origin, parts);
                    Ok(())
                })?;
            }
            (Field::Data | Field::DataString, _) => data(value, Some(name), origin, parts),
            (Field::Schema, _) => schema(value, origin, parts),
            (Field::Encrypted, Node::String(blob)) => {
                if !shape::is_opaque(&blob.value) {
                    push(parts, blob, None, Origin::Model, Class::Blob);
                }
            }
            (Field::ClientMetadata, _) => client_metadata(value, Some(name), 0, parts)?,
            (Field::UserId, Node::String(text)) => user_id(text, parts)?,
            // Limits in tokens. A longer number is something else.
            (Field::Setting, Node::Number(n)) if n.value.len() <= 7 => {}
            (Field::Encrypted | Field::UserId | Field::Setting | Field::Unknown, _) => {
                // Field names come from the client software. One that does not
                // look like it is user data.
                name_or_text(key, shape::is_word, origin, parts);
                return self.protocol(value, Some(name), scope, parts);
            }
        }
        Ok(())
    }

    /// Keeps strings of the expected shape and analyses the others as text.
    fn structural(
        &self,
        node: &Node<'_>,
        (field, expected): (&str, Shape),
        scope: Scope,
        parts: &mut Parts,
    ) -> Walked {
        let found = node.as_str().and_then(|text| expected.of(text, field));
        if let Some(fixed) = found {
            parts.extend(fixed.map(Part::Fixed));
            return Ok(());
        }
        match node {
            Node::Array(items) => items
                .iter()
                .try_for_each(|item| self.structural(item, (field, expected), scope, parts)),
            _ => self.protocol(node, None, scope, parts),
        }
    }
}

fn is_signed(node: &Node<'_>) -> bool {
    node.str_of("type") == Some("thinking")
        && node.str_of("signature").is_some_and(|s| !s.is_empty())
}

fn origin(node: &Node<'_>, inherited: Origin) -> Origin {
    match (node.str_of("role"), node.str_of("type")) {
        (Some("assistant"), _) => Origin::Model,
        (Some(_), _) => Origin::Client,
        (None, Some(kind)) if is_model_item(kind) => Origin::Model,
        _ => inherited,
    }
}

fn push(parts: &mut Parts, text: &Text<'_>, label: Option<&str>, origin: Origin, class: Class) {
    if !text.value.trim().is_empty() {
        parts.push(Part::Leaf(Leaf {
            at: text.at.clone(),
            text: text.value.to_string(),
            label: label.map(str::to_owned),
            origin,
            class,
        }));
    }
}

/// Short numbers are sizes, lines, ports and counts, which tools need and the
/// engine often takes for something else. They are analysed only in a field
/// that names a code. Longer ones can be a phone, an account or a customer.
fn push_number(parts: &mut Parts, number: &Text<'_>, label: Option<&str>, origin: Origin) {
    const MIN_DIGITS: usize = 6;
    if number.value.len() >= MIN_DIGITS || label.is_some_and(shape::names_a_code) {
        push(parts, number, label, origin, Class::Number);
    }
}

const TOO_DEEP: Unscannable = Unscannable("data nested too deeply");

/// Analyses a string as JSON if it is a JSON container, as text otherwise.
fn nested(
    text: &Text<'_>,
    label: Option<&str>,
    origin: Origin,
    parts: &mut Parts,
    walk: impl FnOnce(&Node<'_>, &mut Parts) -> Walked,
) -> Walked {
    if !json::is_container(&text.value) {
        push(parts, text, label, origin, Class::Text);
        return Ok(());
    }
    let node = match json::parse(&text.value) {
        Ok(node) => node,
        Err(JsonError::TooDeep) => return Err(TOO_DEEP),
        Err(JsonError::Malformed | JsonError::DuplicateKey) => {
            push(parts, text, label, origin, Class::Text);
            return Ok(());
        }
    };
    let mut inner = Vec::new();
    walk(&node, &mut inner)?;
    parts.push(Part::Nested {
        at: text.at.clone(),
        source: text.value.to_string(),
        parts: inner,
    });
    Ok(())
}

fn data(node: &Node<'_>, label: Option<&str>, origin: Origin, parts: &mut Parts) {
    match node {
        Node::Object(members) => {
            for (key, value) in members {
                push(parts, key, None, origin, Class::Text);
                data(value, Some(&key.value), origin, parts);
            }
        }
        Node::Array(items) => items.iter().for_each(|i| data(i, label, origin, parts)),
        Node::String(text) => push(parts, text, label, origin, Class::Text),
        Node::Number(number) => push_number(parts, number, label, origin),
        Node::Literal => {}
    }
}

fn schema(node: &Node<'_>, origin: Origin, parts: &mut Parts) {
    let members = match node {
        Node::Object(members) => members,
        Node::Array(items) => return items.iter().for_each(|i| schema(i, origin, parts)),
        _ => return data(node, None, origin, parts),
    };
    for (key, value) in members {
        match (key.value.as_ref(), value) {
            (
                "properties" | "patternProperties" | "$defs" | "definitions" | "dependentSchemas",
                Node::Object(entries),
            ) => {
                for (name, entry) in entries {
                    property(name, origin, parts);
                    schema(entry, origin, parts);
                }
            }
            ("required", Node::Array(names)) => {
                for name in names {
                    match name {
                        Node::String(name) => property(name, origin, parts),
                        _ => data(name, None, origin, parts),
                    }
                }
            }
            ("type" | "format", Node::String(word)) => {
                name_or_text(word, shape::is_word, origin, parts);
            }
            ("type", Node::Array(words)) => {
                for word in words {
                    match word {
                        Node::String(word) => name_or_text(word, shape::is_word, origin, parts),
                        _ => data(word, None, origin, parts),
                    }
                }
            }
            ("$schema" | "$ref" | "$id", Node::String(uri)) => {
                name_or_text(uri, shape::is_schema_ref, origin, parts);
            }
            (name @ ("enum" | "const" | "default" | "example" | "examples"), _) => {
                data(value, Some(name), origin, parts);
            }
            (
                "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" | "multipleOf"
                | "minLength" | "maxLength" | "minItems" | "maxItems" | "minProperties"
                | "maxProperties" | "minContains" | "maxContains",
                Node::Number(_),
            ) => {}
            _ => {
                property(key, origin, parts);
                schema(value, origin, parts);
            }
        }
    }
}

/// Providers refuse a schema whose property names have another shape, so a
/// token cannot stand for one.
fn property(name: &Text<'_>, origin: Origin, parts: &mut Parts) {
    name_or_text(name, shape::is_property, origin, parts);
}

fn name_or_text(name: &Text<'_>, is_name: fn(&str) -> bool, origin: Origin, parts: &mut Parts) {
    if is_name(&name.value) {
        parts.push(Part::Fixed(Fixed {
            label: None,
            text: name.value.to_string(),
            place: NAMES,
        }));
    } else {
        push(parts, name, None, origin, Class::Text);
    }
}

/// Data the client sends about itself: identifiers, but also paths and
/// repository addresses, sometimes as JSON inside a string. `level` counts the
/// strings opened so far: the clients use one.
fn client_metadata(
    node: &Node<'_>,
    label: Option<&str>,
    level: usize,
    parts: &mut Parts,
) -> Walked {
    const MAX_LEVEL: usize = 4;
    match node {
        Node::Object(members) => {
            for (key, value) in members {
                name_or_text(key, shape::is_word, Origin::Client, parts);
                client_metadata(value, Some(&key.value), level, parts)?;
            }
        }
        Node::Array(items) => {
            for item in items {
                client_metadata(item, label, level, parts)?;
            }
        }
        Node::String(text) if shape::is_id(&text.value) => {}
        Node::String(text) => {
            nested(text, label, Origin::Client, parts, |node, parts| {
                if level == MAX_LEVEL {
                    return Err(TOO_DEEP);
                }
                client_metadata(node, label, level + 1, parts)
            })?;
        }
        Node::Number(number) => push_number(parts, number, label, Origin::Client),
        Node::Literal => {}
    }
    Ok(())
}

fn user_id(text: &Text<'_>, parts: &mut Parts) -> Walked {
    if json::is_container(&text.value)
        && !matches!(
            json::parse(&text.value),
            Err(JsonError::Malformed | JsonError::DuplicateKey)
        )
    {
        return nested(text, None, Origin::Client, parts, |node, parts| {
            client_metadata(node, None, 1, parts)
        });
    }
    if !shape::is_id(&text.value) {
        push(parts, text, None, Origin::Client, Class::UserId);
    }
    Ok(())
}
