//! Finds which conversation a request belongs to.

use std::fmt::Write as _;

use axum::http::HeaderMap;

use crate::cache;
use crate::json::{self, Node};
use crate::provider::Provider;

/// Returns a stable identifier for the conversation. It includes the user, so
/// that two people can never share a mapping, whatever their clients send. It
/// starts with the name of the user: the store of a server deletes the
/// sessions of an account with it, see [`tv_core::sessions_of`].
pub fn session_id(user: &str, provider: Provider, headers: &HeaderMap, body: &Node<'_>) -> String {
    let (source, value) = announced(headers, body)
        .map(|id| ("announced", id))
        .unwrap_or_else(|| ("derived", first_message(body)));
    let hash = cache::key(&["session", user, provider.name(), source, &value]);
    let owner = tv_core::sessions_of("gateway", user);
    hash[..16].iter().fold(owner, |mut id, byte| {
        let _ = write!(id, "{byte:02x}");
        id
    })
}

fn announced(headers: &HeaderMap, body: &Node<'_>) -> Option<String> {
    let header = ["x-claude-code-session-id", "session-id", "session_id"]
        .iter()
        .find_map(|name| headers.get(*name)?.to_str().ok());
    let from_header = header.map(str::to_owned);
    from_header
        .or_else(|| {
            let user = body.get("metadata")?.str_of("user_id")?;
            let user = json::parse_container(user)?;
            user.str_of("session_id").map(str::to_owned)
        })
        .or_else(|| {
            let metadata = body.get("client_metadata")?;
            metadata.str_of("session_id").map(str::to_owned)
        })
        .or_else(|| body.str_of("prompt_cache_key").map(str::to_owned))
        .filter(|id| !id.is_empty())
}

/// A client that says nothing still sends its whole history, whose first
/// message does not change. Two conversations of the same user that start
/// alike share a mapping, which is harmless.
fn first_message(body: &Node<'_>) -> String {
    let messages = body.get("messages").or_else(|| body.get("input"));
    let first = match messages {
        Some(Node::Array(items)) => items
            .iter()
            .find(|item| item.str_of("role") == Some("user"))
            .or(items.first()),
        other => other,
    };
    let mut text = String::new();
    if let Some(first) = first {
        collect(first, &mut text);
    }
    text
}

fn collect(node: &Node<'_>, out: &mut String) {
    match node {
        Node::Object(members) => members
            .iter()
            // Cache markers move from one message to the next.
            .filter(|(key, _)| key.value != "cache_control")
            .for_each(|(_, value)| collect(value, out)),
        Node::Array(items) => items.iter().for_each(|item| collect(item, out)),
        Node::String(text) => {
            out.push_str(&text.value);
            out.push('\n');
        }
        Node::Number(_) | Node::Literal => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_names_its_owner_before_a_part_without_separator() {
        let Ok(body) = json::parse(r#"{"messages":[{"role":"user","content":"Hello"}]}"#) else {
            panic!("valid JSON");
        };
        let id = session_id("Carol/Team", Provider::OpenAi, &HeaderMap::new(), &body);
        let owner = tv_core::sessions_of("gateway", "carol/team");
        let Some(rest) = id.strip_prefix(owner.as_str()) else {
            panic!("{id} does not start with its owner");
        };
        assert_eq!(rest.len(), 32);
        assert!(rest.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
