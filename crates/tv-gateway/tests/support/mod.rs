//! A gateway in front of a mock provider that records everything it receives.
#![allow(dead_code)] // Each test binary uses its own part.

use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::Router;
use base64::prelude::{
    Engine as _, BASE64_STANDARD, BASE64_STANDARD_NO_PAD, BASE64_URL_SAFE_NO_PAD,
};
use serde_json::{json, Value};
use tv_core::{
    Activity, ActivityLog, DetectOptions, Engine, EngineError, EntityType, MemoryStore, Outcome,
    SessionStore, Span, StoreError,
};
use tv_gateway::{router, GatewayConfig, GatewayState, Provider};

/// Fictitious values with everything that makes masking and restoring hard.
pub fn secrets() -> Vec<(&'static str, String)> {
    vec![
        ("PERSON", "Zoé Lebrun-Ñandú".into()),
        ("EMAIL", "zoe.lebrun+test@example.com".into()),
        (
            "API_SECRET",
            ["sk", "ant", "Zz9yXw8vUt7sRq6pOn5m"].join("-"),
        ),
        ("PASSWORD", "p\"a\\ss\nw<o>rd\t🔑".into()),
        ("PHONE", "33612345678".into()),
        (
            "PRIVATE_KEY",
            format!(
                "-----BEGIN {0}-----\nabc/def+\n-----END {0}-----",
                "TEST KEY"
            ),
        ),
    ]
}

/// Identifier of a session, an account or a request.
pub fn uuid(number: u64) -> String {
    format!("0193e6a0-1c7b-7d2e-9c53-{number:012x}")
}

/// Finds known values and nothing else.
pub struct KnownValues(pub Vec<(&'static str, String)>);

impl Engine for KnownValues {
    fn version(&self) -> &str {
        "known-values"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let mut spans = Vec::new();
        for (entity, value) in &self.0 {
            for (start, found) in text.match_indices(value.as_str()) {
                spans.push(Span {
                    start,
                    end: start + found.len(),
                    entity: EntityType::new(*entity)?,
                    score: 1.0,
                });
            }
        }
        Ok(spans)
    }
}

#[derive(Clone, Default)]
pub struct Log(pub Arc<Mutex<Vec<Activity>>>);

impl ActivityLog for Log {
    fn record(&self, activity: Activity) -> Result<(), StoreError> {
        self.0.lock().unwrap().push(activity);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Received {
    pub uri: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Received {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    /// Everything the provider got, as text.
    pub fn everything(&self) -> String {
        format!(
            "{} {:?} {}",
            self.uri,
            self.headers,
            String::from_utf8_lossy(&self.body)
        )
    }
}

type Responder = dyn Fn(&Received) -> Response + Send + Sync;

/// Starts a mock provider. Returns its address and what it receives.
pub async fn provider(
    respond: impl Fn(&Received) -> Response + Send + Sync + 'static,
) -> (String, Arc<Mutex<Vec<Received>>>) {
    let received = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&received);
    let respond: Arc<Responder> = Arc::new(respond);
    let app = Router::new().fallback(move |request: Request| {
        let (log, respond) = (Arc::clone(&log), Arc::clone(&respond));
        async move {
            let (parts, body) = request.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let got = Received {
                uri: parts.uri.to_string(),
                headers: parts.headers,
                body,
            };
            let response = respond(&got);
            log.lock().unwrap().push(got);
            response
        }
    });
    (serve(app).await, received)
}

pub async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

pub struct Setup {
    pub url: String,
    pub received: Arc<Mutex<Vec<Received>>>,
    pub log: Log,
    pub client: reqwest::Client,
}

pub struct Options {
    pub engine: Arc<dyn Engine>,
    pub store: Arc<dyn SessionStore>,
    pub activity: Option<Arc<dyn ActivityLog>>,
    pub config: GatewayConfig,
    pub change: Box<dyn FnOnce(GatewayState) -> GatewayState + Send>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            engine: Arc::new(KnownValues(secrets())),
            store: Arc::new(MemoryStore::default()),
            activity: None,
            config: GatewayConfig::default(),
            change: Box::new(|state| state),
        }
    }
}

pub async fn gateway(
    options: Options,
    respond: impl Fn(&Received) -> Response + Send + Sync + 'static,
) -> Setup {
    let (upstream, received) = provider(respond).await;
    let url = front(&upstream, options).await;
    Setup {
        url: url.0,
        received,
        log: url.1,
        client: reqwest::Client::new(),
    }
}

pub async fn front(upstream: &str, options: Options) -> (String, Log) {
    let log = Log::default();
    let activity = options.activity.unwrap_or_else(|| Arc::new(log.clone()));
    let mut config = options.config;
    for provider in [Provider::Anthropic, Provider::OpenAi, Provider::ChatGpt] {
        config.upstreams = config.upstreams.with(provider, upstream).unwrap();
    }
    let state = GatewayState::new(options.engine, options.store, activity, config).unwrap();
    (serve(router((options.change)(state))).await, log)
}

impl Setup {
    pub async fn post(&self, path: &str, body: &Value) -> (StatusCode, String) {
        self.post_raw(path, body.to_string()).await
    }

    pub async fn post_raw(
        &self,
        path: &str,
        body: impl Into<reqwest::Body>,
    ) -> (StatusCode, String) {
        let response = self
            .client
            .post(format!("{}{path}", self.url))
            .header("content-type", "application/json")
            .header("session-id", uuid(1))
            .body(body)
            .send()
            .await
            .unwrap();
        (response.status(), response.text().await.unwrap())
    }

    pub fn last(&self) -> Received {
        self.received.lock().unwrap().last().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.received.lock().unwrap().len()
    }

    pub fn outcomes(&self) -> Vec<Outcome> {
        let log = self.log.0.lock().unwrap();
        log.iter()
            .map(|activity| activity.outcome.clone())
            .collect()
    }
}

/// Writings of `value` that anyone could read back.
pub fn forms(value: &str) -> Vec<String> {
    let json = Value::from(value).to_string();
    let json = json[1..json.len() - 1].to_owned();
    let twice = Value::from(json.as_str()).to_string();
    let ascii: String = value
        .encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(byte) if byte.is_ascii_graphic() => char::from(byte).to_string(),
            _ => format!("\\u{unit:04x}"),
        })
        .collect();
    let percent = value
        .bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    let hex = value.bytes().map(|b| format!("{b:02x}")).collect();
    vec![
        value.to_owned(),
        twice[1..twice.len() - 1].to_owned(),
        json,
        ascii,
        percent,
        hex,
        BASE64_STANDARD.encode(value),
        BASE64_STANDARD_NO_PAD.encode(value),
        BASE64_URL_SAFE_NO_PAD.encode(value),
    ]
}

/// Fails if any secret can be read in `text`.
pub fn assert_clean(text: &str, context: &str) {
    for (entity, value) in secrets() {
        for form in forms(&value) {
            assert!(!text.contains(&form), "{entity} leaked: {context}");
        }
    }
}

pub fn json_reply(body: &Value) -> Response {
    Response::builder()
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

pub fn stream_reply(body: impl Into<Body>) -> Response {
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(body.into())
        .unwrap()
}

/// Requests with the shapes recorded from Claude Code and Codex, and the other
/// blocks their APIs accept. Every string in them is a place to hide a secret.
pub fn requests() -> Vec<(&'static str, Value)> {
    let schema = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "type": "object",
        "description": "Arguments",
        "properties": {
            "path": {"type": "string", "description": "A path", "default": "src", "pattern": "^.*$"},
            "mode": {"type": ["string", "null"], "enum": ["fast", "slow"], "examples": ["fast"]},
            "nested": {"anyOf": [{"$ref": "#/$defs/item"}, {"const": "x"}]}
        },
        "$defs": {"item": {"type": "object", "title": "Item"}},
        "required": ["path"],
        "additionalProperties": false
    });
    let call =
        json!({"path": "src/main.rs", "env": {"HOST": "db", "PORTS": [5432, 100]}, "ok": true});
    vec![
        (
            "/anthropic/v1/messages?beta=true",
            json!({
                "model": "claude-opus-5-5",
                "max_tokens": 32000,
                "stream": true,
                "metadata": {"user_id": json!({
                    "device_id": "ab".repeat(32),
                    "account_uuid": uuid(1),
                    "session_id": uuid(2)
                }).to_string()},
                "thinking": {"type": "adaptive", "display": "summarized"},
                "output_config": {"effort": "high", "format": {"type": "json_schema", "schema": schema}},
                "context_management": {"edits": [{"type": "clear_thinking_20251015", "keep": "all"}]},
                "safeguards": [{"type": "dangerous_tool_use", "policy": "Ask first"}],
                "stop_sequences": ["END"],
                "system": [
                    {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.351.abc; cc_entrypoint=cli; cch=00000;"},
                    {"type": "text", "text": "You are an agent.", "cache_control": {"type": "ephemeral", "ttl": "1h"}}
                ],
                "tools": [
                    {"name": "Bash", "description": "Runs a command", "input_schema": schema,
                     "input_examples": [call], "defer_loading": true, "cache_control": {"type": "ephemeral"}},
                    {"type": "web_search_20250305", "name": "web_search", "allowed_domains": ["docs.rs"],
                     "user_location": {"type": "approximate", "city": "Lyon"}}
                ],
                "tool_choice": {"type": "tool", "name": "Bash"},
                "messages": [
                    {"role": "user", "content": "Hello"},
                    {"role": "system", "content": "Reminder"},
                    {"role": "assistant", "content": [
                        {"type": "text", "text": "Let me look.", "citations": [
                            {"type": "char_location", "cited_text": "a", "document_title": "t", "document_index": 0}]},
                        {"type": "tool_use", "id": "toolu_01AbCdEf", "name": "Bash", "input": call},
                        {"type": "server_tool_use", "id": "srvtoolu_01AbCdEf", "name": "web_search", "input": {"query": "rust"}},
                        {"type": "web_search_tool_result", "tool_use_id": "srvtoolu_01AbCdEf", "content": [
                            {"type": "web_search_result", "title": "Rust", "url": "https://docs.rs", "page_age": "1 day"}]}
                    ]},
                    {"role": "user", "content": [
                        {"type": "tool_result", "tool_use_id": "toolu_01AbCdEf", "content": "plain", "is_error": false},
                        {"type": "tool_result", "tool_use_id": "toolu_01AbCdEg", "content": [
                            {"type": "text", "text": "block"},
                            {"type": "tool_reference", "tool_name": "mcp__crm__find"},
                            {"type": "search_result", "source": "https://crm", "title": "Doc", "content": [{"type": "text", "text": "x"}]}]},
                        {"type": "document", "title": "Notes", "context": "ctx",
                         "source": {"type": "text", "media_type": "text/plain", "data": "plain text"}},
                        {"type": "a_future_block", "some_field": {"deep": ["value", {"deeper": "value"}]}}
                    ]}
                ],
                "a_future_field": {"list": ["value"], "text": "value"}
            }),
        ),
        (
            "/anthropic/v1/messages/count_tokens?beta=true",
            json!({
                "model": "claude-opus-5-5",
                "system": "You are an agent.",
                "messages": [{"role": "user", "content": [{"type": "text", "text": "Hello"}]}]
            }),
        ),
        (
            "/openai/v1/responses",
            json!({
                "model": "gpt-5.5-codex",
                "instructions": "You are Codex.",
                "input": [
                    {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "rules"}]},
                    {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Hello"}]},
                    {"type": "reasoning", "id": "rs_01ab", "summary": [{"type": "summary_text", "text": "plan"}], "content": null},
                    {"type": "message", "role": "assistant", "phase": "commentary", "content": [{"type": "output_text", "text": "Looking"}]},
                    {"type": "function_call", "name": "exec_command", "arguments": call.to_string(), "call_id": "call_01ab"},
                    {"type": "function_call", "name": "exec_command", "arguments": "not json", "call_id": "call_01ac"},
                    {"type": "function_call_output", "call_id": "call_01ab", "output": "done"},
                    {"type": "function_call_output", "call_id": "call_01ac", "output": [{"type": "input_text", "text": "done"}]},
                    {"type": "custom_tool_call", "status": "completed", "call_id": "call_01ad", "name": "apply_patch", "input": "*** Begin Patch"},
                    {"type": "custom_tool_call_output", "call_id": "call_01ad", "output": "ok"},
                    {"type": "local_shell_call", "call_id": "call_01ae", "status": "completed",
                     "action": {"type": "exec", "command": ["ls", "-l"], "env": {"A": "b"}, "working_directory": "/srv"}},
                    {"type": "web_search_call", "status": "completed", "action": {"type": "search", "query": "rust"}},
                    {"type": "tool_search_call", "call_id": "call_01af", "execution": "client", "arguments": {"query": "crm"}},
                    {"type": "tool_search_output", "call_id": "call_01af", "status": "completed", "execution": "client",
                     "tools": [{"type": "function", "name": "find", "description": "Finds", "parameters": schema}]},
                    {"type": "agent_message", "author": "root", "recipient": "child", "content": [{"type": "input_text", "text": "go"}]},
                    {"type": "compaction_trigger"}
                ],
                "tools": [
                    {"type": "function", "name": "exec_command", "description": "Runs", "strict": false, "parameters": schema},
                    {"type": "custom", "name": "apply_patch", "description": "Patches",
                     "format": {"type": "grammar", "syntax": "lark", "definition": "start: x"}}
                ],
                "tool_choice": "auto",
                "parallel_tool_calls": true,
                "reasoning": {"effort": "high", "summary": "auto"},
                "text": {"verbosity": "low", "format": {"type": "json_schema", "name": "out", "schema": schema}},
                "include": ["reasoning.encrypted_content"],
                "prompt_cache_key": uuid(1),
                "safety_identifier": "user 7",
                "user": "user 7",
                "store": false,
                "stream": true,
                "client_metadata": {
                    "session_id": uuid(1),
                    "x-codex-turn-metadata": json!({
                        "turn_id": uuid(3),
                        "workspaces": {"/srv/project": {"associated_remote_urls": {"origin": "git@host:a/b.git"}}},
                        "sandbox": "none"
                    }).to_string()
                }
            }),
        ),
        (
            "/openai/v1/chat/completions",
            json!({
                "model": "gpt-5.5",
                "stream": false,
                "messages": [
                    {"role": "system", "content": "You are helpful."},
                    {"role": "user", "name": "someone", "content": [{"type": "text", "text": "Hello"}]},
                    {"role": "assistant", "content": null, "refusal": "no", "tool_calls": [
                        {"id": "call_01ab", "type": "function", "function": {"name": "find", "arguments": call.to_string()}}]},
                    {"role": "tool", "tool_call_id": "call_01ab", "content": "done"}
                ],
                "tools": [{"type": "function", "function": {"name": "find", "description": "Finds", "parameters": schema}}],
                "metadata": {"project": "value"},
                "stop": "END"
            }),
        ),
    ]
}

/// Records every log line of the process, at every level.
#[derive(Clone, Default)]
pub struct Logs(Arc<Mutex<String>>);

impl Logs {
    pub fn start() -> Self {
        let logs = Self::default();
        tracing::subscriber::set_global_default(logs.clone()).unwrap();
        logs
    }

    pub fn text(&self) -> String {
        self.0.lock().unwrap().clone()
    }
}

impl tracing::Subscriber for Logs {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut Line(&mut self.0.lock().unwrap()));
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Line(&mut self.0.lock().unwrap()));
    }

    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut Line(&mut self.0.lock().unwrap()));
    }

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

struct Line<'a>(&'a mut String);

impl tracing::field::Visit for Line<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{field}={value:?}\n"));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.push_str(&format!("{field}={value}\n"));
    }
}
