//! A client of the Model Context Protocol over HTTP, reduced to what the
//! conversations need: the list of the tools, and one call.
//!
//! It speaks the version of the specification in force, where every request
//! stands alone, and the older ones that start with a handshake. Everything
//! the server says is the text of strangers, and its size and its time are
//! bounded.

use std::future::Future;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use reqwest::{Response, StatusCode};
use serde_json::{json, Value};
use tokio::time::{timeout_at, Instant};
use url::Url;

use super::address::{was_forbidden, Inside};
use super::definition::{read_all, Definition, MOST};
use super::Trouble;
use crate::settings::Secret;

const VERSION: &str = "2026-07-28";
/// Versions with a handshake, newest first.
const OLDER: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];
/// Errors that only a server of the current version answers.
const CURRENT_ERRORS: std::ops::RangeInclusive<i64> = -32022..=-32020;

/// To list the tools, with all the pages.
const LISTING: Duration = Duration::from_secs(20);
/// One call. A slow server must not hold a conversation.
pub const CALLING: Duration = Duration::from_secs(60);
const LARGEST: usize = 2 * 1024 * 1024;
const PAGES: usize = 10;
const SESSION: usize = 256;

/// How a server wants to be spoken to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Manner {
    Current,
    /// After a handshake, with the session it opened, if any.
    Older {
        version: &'static str,
        session: Option<String>,
    },
}

/// A server, and the right to use it.
pub struct Peer<'a> {
    pub client: &'a reqwest::Client,
    pub inside: &'a Inside,
    pub url: &'a Url,
    pub token: Option<&'a Secret>,
}

/// What a call gave.
#[derive(Debug, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    /// The tool says that it failed. The text explains why.
    pub failed: bool,
}

/// Why a request was not understood, as opposed to a [`Trouble`].
enum Reply {
    Result(Value),
    /// Code and message of a JSON-RPC error.
    Error(i64, String),
    /// The request itself was refused, as an older server does.
    NotUnderstood(StatusCode),
}

/// A refusal to go on without a token, and what it says about getting one.
pub async fn challenge(peer: &Peer<'_>) -> Result<Option<String>, Trouble> {
    let until = Instant::now() + LISTING;
    let request = current("tools/list", json!({}), &[]);
    let answer = within(until, post(peer, request, &Manner::Current)).await?;
    let header = answer.headers().get("www-authenticate");
    let header = header.and_then(|value| value.to_str().ok());
    Ok(match answer.status() {
        StatusCode::UNAUTHORIZED => Some(header.unwrap_or_default().to_owned()),
        _ => None,
    })
}

/// The tools that the server describes, and how to speak to it.
pub async fn tools(peer: &Peer<'_>) -> Result<(Vec<Definition>, Manner), Trouble> {
    let until = Instant::now() + LISTING;
    within(until, async {
        match list(peer, &Manner::Current, until).await? {
            Ok(tools) => Ok((tools, Manner::Current)),
            Err(()) => {
                let manner = greet(peer, until).await?;
                let tools = list(peer, &manner, until).await?;
                Ok((tools.map_err(|()| Trouble::Unexpected)?, manner))
            }
        }
    })
    .await
}

/// `Err(())` when the server does not understand this manner.
async fn list(
    peer: &Peer<'_>,
    manner: &Manner,
    until: Instant,
) -> Result<Result<Vec<Definition>, ()>, Trouble> {
    let mut tools: Vec<Value> = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..PAGES {
        let params = match &cursor {
            Some(cursor) => json!({ "cursor": cursor }),
            None => json!({}),
        };
        let mut answer = match ask(peer, manner, "tools/list", params, &[], until).await? {
            Reply::Result(answer) => answer,
            Reply::Error(..) | Reply::NotUnderstood(_) if tools.is_empty() => return Ok(Err(())),
            _ => return Err(Trouble::Unexpected),
        };
        match answer["tools"].take() {
            Value::Array(page) => tools.extend(page),
            _ => return Err(Trouble::Unexpected),
        }
        cursor = answer["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() || tools.len() >= MOST {
            break;
        }
    }
    Ok(Ok(read_all(&tools)))
}

/// The handshake of the older versions.
async fn greet(peer: &Peer<'_>, until: Instant) -> Result<Manner, Trouble> {
    let hello = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": OLDER[0],
            "capabilities": {},
            "clientInfo": client_info(),
        },
    });
    let first = Manner::Older {
        version: OLDER[0],
        session: None,
    };
    let request = Request {
        body: hello,
        // The version is not agreed yet.
        headers: Vec::new(),
    };
    let answer = within(until, post(peer, request, &first)).await?;
    let session = answer.headers().get("mcp-session-id");
    let session = session
        .map(|session| session.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| Trouble::Unexpected)?;
    if session.as_ref().is_some_and(|id| id.len() > SESSION) {
        return Err(Trouble::Unexpected);
    }
    let Reply::Result(answer) = within(until, read(answer)).await? else {
        return Err(Trouble::Unexpected);
    };
    let agreed = answer["protocolVersion"].as_str();
    let version = OLDER.iter().find(|version| Some(**version) == agreed);
    let manner = Manner::Older {
        version: version.ok_or(Trouble::Version)?,
        session,
    };
    let ready = Request {
        body: json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        headers: Vec::new(),
    };
    let answer = within(until, post(peer, ready, &manner)).await?;
    match answer.status() {
        status if status.is_success() => Ok(manner),
        _ => Err(Trouble::Unexpected),
    }
}

/// Uses a tool, once. Nothing is sent again after a failure: the server may
/// have done what was asked.
pub async fn call(
    peer: &Peer<'_>,
    manner: &Manner,
    tool: &Definition,
    arguments: &Value,
    until: Instant,
) -> Result<Said, Trouble> {
    let params = json!({ "name": tool.name, "arguments": arguments });
    let mut headers = vec![("Mcp-Name".to_owned(), header_value(&tool.name))];
    for (path, name) in &tool.headers {
        let value = path
            .iter()
            .try_fold(arguments, |value, field| value.get(field));
        let value = match value {
            Some(Value::String(text)) => text.clone(),
            Some(value @ (Value::Number(_) | Value::Bool(_))) => value.to_string(),
            _ => continue,
        };
        headers.push((format!("Mcp-Param-{name}"), header_value(&value)));
    }
    match ask(peer, manner, "tools/call", params, &headers, until).await? {
        Reply::Result(answer) => said(&answer),
        Reply::Error(_, message) => Ok(Said {
            text: readable(message),
            failed: true,
        }),
        Reply::NotUnderstood(StatusCode::NOT_FOUND) => Err(Trouble::SessionOver),
        Reply::NotUnderstood(_) => Err(Trouble::Refused),
    }
}

/// The result of a call as a text.
fn said(answer: &Value) -> Result<Said, Trouble> {
    if answer["resultType"]
        .as_str()
        .is_some_and(|kind| kind != "complete")
    {
        // The server asks the person something else: it is not passed on.
        return Err(Trouble::AsksMore);
    }
    let mut parts = Vec::new();
    for part in answer["content"].as_array().into_iter().flatten() {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        parts.push(match part["type"].as_str() {
            Some("text") => laid_out(text(&part["text"])),
            Some("resource") => match part["resource"]["text"].as_str() {
                Some(_) => format!(
                    "{}\n{}",
                    text(&part["resource"]["uri"]),
                    laid_out(text(&part["resource"]["text"]))
                ),
                None => "(a file that is not text, left out)".to_owned(),
            },
            Some("resource_link") => {
                format!("{} {}", text(&part["name"]), text(&part["uri"]))
            }
            _ => "(an image or a sound, left out)".to_owned(),
        });
    }
    let structured = &answer["structuredContent"];
    if parts.is_empty() && !structured.is_null() {
        parts.push(serde_json::to_string_pretty(structured).map_err(|_| Trouble::Unexpected)?);
    }
    Ok(Said {
        text: readable(parts.join("\n\n")),
        failed: answer["isError"] == true,
    })
}

/// What a server said, without the characters that nobody sees: they would
/// cut a value in two for those who look for it.
fn readable(mut text: String) -> String {
    text.retain(|c| !crate::tools::code::unseen(c));
    if text.trim().is_empty() {
        text = "(nothing came back)".into();
    }
    text
}

/// A JSON text with one field on each line, and its escapes read: a value is
/// then written as people write it, and can be found.
fn laid_out(text: String) -> String {
    let trimmed = text.trim_start();
    if !trimmed.starts_with(['{', '[']) {
        return text;
    }
    serde_json::from_str::<Value>(&text)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or(text)
}

struct Request {
    body: Value,
    headers: Vec<(String, String)>,
}

fn client_info() -> Value {
    json!({ "name": "TokenVeil", "version": env!("CARGO_PKG_VERSION") })
}

fn current(method: &str, mut params: Value, more: &[(String, String)]) -> Request {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": VERSION,
        "io.modelcontextprotocol/clientInfo": client_info(),
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let mut headers = vec![("Mcp-Method".to_owned(), method.to_owned())];
    headers.extend_from_slice(more);
    Request {
        body: json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
        headers,
    }
}

/// A value that cannot end a header, nor be taken for an encoded one.
fn header_value(text: &str) -> String {
    let plain = text.bytes().all(|byte| (0x20..0x7f).contains(&byte))
        && text.trim() == text
        && !(text.starts_with("=?base64?") && text.ends_with("?="));
    if plain {
        text.to_owned()
    } else {
        format!("=?base64?{}?=", STANDARD.encode(text))
    }
}

async fn within<T>(
    until: Instant,
    work: impl Future<Output = Result<T, Trouble>>,
) -> Result<T, Trouble> {
    timeout_at(until, work)
        .await
        .map_err(|_| Trouble::Timeout)?
}

async fn ask(
    peer: &Peer<'_>,
    manner: &Manner,
    method: &str,
    params: Value,
    headers: &[(String, String)],
    until: Instant,
) -> Result<Reply, Trouble> {
    let request = match manner {
        Manner::Current => current(method, params, headers),
        Manner::Older { .. } => Request {
            body: json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }),
            headers: Vec::new(),
        },
    };
    within(until, async {
        read(post(peer, request, manner).await?).await
    })
    .await
}

async fn post(peer: &Peer<'_>, request: Request, manner: &Manner) -> Result<Response, Trouble> {
    peer.inside.check(peer.url)?;
    let body = serde_json::to_vec(&request.body).map_err(|_| Trouble::Unexpected)?;
    let mut sent = peer
        .client
        .post(peer.url.clone())
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(body);
    sent = match manner {
        Manner::Current => sent.header("mcp-protocol-version", VERSION),
        Manner::Older { version, session } => {
            let sent = sent.header("mcp-protocol-version", *version);
            match session {
                Some(session) => sent.header("mcp-session-id", session),
                None => sent,
            }
        }
    };
    for (name, value) in request.headers {
        sent = sent.header(name, value);
    }
    if let Some(token) = peer.token {
        sent = sent.bearer_auth(token.expose());
    }
    sent.send().await.map_err(unreachable)
}

/// The address can hold a name of the company: it stays out of the log.
pub fn unreachable(error: reqwest::Error) -> Trouble {
    if was_forbidden(&error) {
        return Trouble::Address;
    }
    tracing::warn!(error = %error.without_url(), "a connector did not answer");
    Trouble::Unreachable
}

/// The whole body, if it is not too large.
pub async fn body(mut answer: Response, largest: usize) -> Result<Vec<u8>, Trouble> {
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(unreachable)? {
        if body.len() + chunk.len() > largest {
            return Err(Trouble::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn read(answer: Response) -> Result<Reply, Trouble> {
    let status = answer.status();
    match status.as_u16() {
        401 => return Err(Trouble::SignIn),
        403 => return Err(Trouble::Forbidden),
        429 => return Err(Trouble::Busy),
        300..=399 => return Err(Trouble::Redirected),
        500.. => return Err(Trouble::Refused),
        _ => {}
    }
    let kind = answer.headers().get("content-type");
    let events = kind
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("text/event-stream"));
    if events && status.is_success() {
        return last_event(answer).await;
    }
    let body = body(answer, LARGEST).await?;
    let message = serde_json::from_slice::<Value>(&body).ok();
    let reply = message.as_ref().and_then(reply);
    match reply {
        Some(Reply::Error(code, message)) if !status.is_success() => {
            Ok(if CURRENT_ERRORS.contains(&code) {
                // It speaks this version, and is not satisfied.
                if code == -32022 && offers_older(&body) {
                    return Ok(Reply::NotUnderstood(status));
                }
                Reply::Error(code, message)
            } else {
                Reply::NotUnderstood(status)
            })
        }
        Some(reply) if status.is_success() => Ok(reply),
        _ if status.is_client_error() => Ok(Reply::NotUnderstood(status)),
        _ => Err(Trouble::Unexpected),
    }
}

fn offers_older(body: &[u8]) -> bool {
    let message: Value = serde_json::from_slice(body).unwrap_or_default();
    let supported = message["error"]["data"]["supported"].as_array();
    supported.is_some_and(|supported| {
        let known = |version: &Value| version.as_str().is_some_and(|v| OLDER.contains(&v));
        supported.iter().any(known)
    })
}

/// The answer to the only request of a connection.
fn reply(message: &Value) -> Option<Reply> {
    // A server that could not read the request does not know its number.
    if message["id"] != 1 && !(message["id"].is_null() && message.get("error").is_some()) {
        return None;
    }
    if let Some(result) = message.get("result").filter(|result| result.is_object()) {
        return Some(Reply::Result(result.clone()));
    }
    let error = message.get("error")?;
    Some(Reply::Error(
        error["code"].as_i64()?,
        error["message"].as_str().unwrap_or_default().to_owned(),
    ))
}

/// Reads events until the answer. What the server says in between is ignored.
async fn last_event(mut answer: Response) -> Result<Reply, Trouble> {
    let mut read = 0;
    let mut line = Vec::new();
    let mut data = String::new();
    while let Some(chunk) = answer.chunk().await.map_err(unreachable)? {
        read += chunk.len();
        if read > LARGEST {
            return Err(Trouble::TooLarge);
        }
        for byte in chunk {
            if byte != b'\n' {
                line.push(byte);
                continue;
            }
            let text = String::from_utf8_lossy(&line).into_owned();
            line.clear();
            let text = text.trim_end_matches('\r');
            if let Some(more) = text.strip_prefix("data:") {
                data.push_str(more.strip_prefix(' ').unwrap_or(more));
                data.push('\n');
            } else if text.is_empty() {
                let event = serde_json::from_str::<Value>(&std::mem::take(&mut data));
                if let Some(reply) = event.ok().as_ref().and_then(reply) {
                    return Ok(reply);
                }
            }
        }
    }
    Err(Trouble::Unexpected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_carries_any_text_safely() {
        for (text, sent) in [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(header_value(text), sent);
        }
    }

    /// Takes the connection, and then writes `head` and nothing more.
    async fn silent(head: &'static str) -> Url {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.write_all(head.as_bytes()).await.unwrap();
            std::future::pending::<()>().await;
        });
        Url::parse(&url).unwrap()
    }

    #[tokio::test]
    async fn a_silent_server_is_left() {
        let tool = Definition::read(&json!({ "name": "t", "inputSchema": {} })).unwrap();
        let inside = Inside::new(&["127.0.0.1".into()]);
        let client = super::super::address::Clients::default();
        let client = client.get(&inside).unwrap();
        let stream = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n: wait\n\n";
        for head in ["", stream] {
            let url = silent(head).await;
            let peer = Peer {
                client: &client,
                inside: &inside,
                url: &url,
                token: None,
            };
            let until = Instant::now() + Duration::from_millis(300);
            let nothing = json!({});
            let called = call(&peer, &Manner::Current, &tool, &nothing, until);
            let called = tokio::time::timeout(Duration::from_secs(5), called).await;
            assert_eq!(called.expect("it goes on"), Err(Trouble::Timeout));
        }
    }

    #[test]
    fn a_result_becomes_a_text_that_can_be_searched() {
        let answer = json!({ "content": [
            { "type": "text", "text": "Zo\u{200b}é" },
            { "type": "text", "text": "{\"name\":\"Zo\\u00e9\",\"age\":3}" },
            { "type": "image", "data": "AAAA" },
            { "type": "resource", "resource": { "uri": "file:///a", "text": "b" } },
            { "type": "resource_link", "name": "c", "uri": "https://c.example" },
        ], "isError": true });
        let said = said(&answer).unwrap();
        assert!(said.failed);
        assert_eq!(
            said.text,
            "Zoé\n\n{\n  \"age\": 3,\n  \"name\": \"Zoé\"\n}\n\n(an image or a sound, left out)\
             \n\nfile:///a\nb\n\nc https://c.example"
        );
        let structured = json!({ "content": [], "structuredContent": { "a": 1 } });
        assert_eq!(super::said(&structured).unwrap().text, "{\n  \"a\": 1\n}");
        let more = json!({ "resultType": "input_required" });
        assert_eq!(super::said(&more), Err(Trouble::AsksMore));
    }
}
