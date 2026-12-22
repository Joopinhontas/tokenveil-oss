//! The OpenAI chat completions format, shared by OpenAI, Mistral, Azure and
//! self-hosted servers.

use async_trait::async_trait;
use reqwest::header::HeaderValue;
use reqwest::RequestBuilder;
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

use crate::http::{check_host, exposed, Client};
use crate::stream::{chat_stream, Reply, SseDecoder};
use crate::{
    ChatRequest, ChatStream, FinishReason, Model, Provider, ProviderError, ProviderKind, Role,
    Secret, Turn, UpstreamAuth,
};

const OPENAI: &str = "https://api.openai.com/v1";
const MISTRAL: &str = "https://api.mistral.ai/v1";
/// Sent to self-hosted servers that ask for no key. They ignore it, and every
/// request then has a credential.
const NO_KEY: &str = "none";

/// OpenAI, Mistral, or a server chosen by an administrator.
pub(crate) struct OpenAi {
    kind: ProviderKind,
    client: Client,
    base: String,
    key: Secret,
}

impl OpenAi {
    pub(crate) fn official(client: Client, key: Secret) -> Self {
        Self::at(ProviderKind::Openai, client, OPENAI, key)
    }

    pub(crate) fn mistral(client: Client, key: Secret) -> Self {
        Self::at(ProviderKind::Mistral, client, MISTRAL, key)
    }

    pub(crate) fn compatible(
        client: Client,
        base_url: &str,
        key: Option<Secret>,
    ) -> Result<Self, ProviderError> {
        let base = parse_base_url(base_url)?;
        let key = key.unwrap_or_else(|| Secret::new(NO_KEY));
        Ok(Self::at(ProviderKind::Local, client, &base, key))
    }

    pub(crate) fn at(kind: ProviderKind, client: Client, base: &str, key: Secret) -> Self {
        Self {
            kind,
            client,
            base: base.to_owned(),
            key,
        }
    }

    fn http(&self) -> &reqwest::Client {
        match self.kind {
            ProviderKind::Local => self.client.local(),
            _ => self.client.cloud(),
        }
    }
}

#[derive(Deserialize)]
struct Listing {
    data: Vec<Listed>,
}

#[derive(Deserialize)]
struct Listed {
    id: String,
    name: Option<String>,
    capabilities: Option<Capabilities>,
    #[serde(default)]
    archived: bool,
    deprecation: Option<Value>,
}

#[derive(Deserialize)]
struct Capabilities {
    #[serde(default)]
    completion_chat: bool,
}

#[async_trait]
impl Provider for OpenAi {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn base_url(&self) -> Option<&str> {
        Some(&self.base)
    }

    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        Ok(UpstreamAuth::Bearer(self.key.clone()))
    }

    async fn verify(&self) -> Result<(), ProviderError> {
        self.list_models().await.map(drop)
    }

    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        let auth = self.upstream_auth().await?;
        let request = self.http().get(format!("{}/models", self.base));
        let listing: Listing = self.client.json_as(request, &auth).await?;
        let mut models: Vec<Model> = listing
            .data
            .into_iter()
            .filter(|m| match self.kind {
                ProviderKind::Openai => is_openai_chat_model(&m.id),
                ProviderKind::Mistral => {
                    !m.archived
                        && m.deprecation.is_none()
                        && m.capabilities.as_ref().is_some_and(|c| c.completion_chat)
                        && !m.id.ends_with("-latest")
                }
                _ => true,
            })
            .map(|m| Model::new(m.id, m.name))
            .collect();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        models.dedup_by(|a, b| a.id == b.id);
        Ok(models)
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        let mut body = chat_body(&request);
        if self.kind == ProviderKind::Openai {
            // Keeps the conversation out of OpenAI's dashboard.
            body["store"] = json!(false);
        }
        if self.kind != ProviderKind::Mistral {
            // Mistral always reports usage and refuses unknown fields.
            body["stream_options"] = json!({"include_usage": true});
        }
        let url = format!("{}/chat/completions", self.base);
        let auth = self.upstream_auth().await?;
        let request = self.http().post(url).json(&body);
        send_chat(&self.client, request, &auth).await
    }
}

/// The address of a self-hosted server, without its final slash.
fn parse_base_url(value: &str) -> Result<String, ProviderError> {
    let url = Url::parse(value.trim())
        .map_err(|_| ProviderError::InvalidAccount("the server address is not a valid URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ProviderError::InvalidAccount(
            "the server address must start with http:// or https://",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ProviderError::InvalidAccount(
            "the server address must not contain credentials",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ProviderError::InvalidAccount(
            "the server address must stop at its path, for example /v1",
        ));
    }
    check_host(&url)?;
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// The listing mixes every kind of model without saying which ones chat.
fn is_openai_chat_model(id: &str) -> bool {
    const OTHER_USES: [&str; 17] = [
        "audio",
        "realtime",
        "instruct",
        "transcribe",
        "tts",
        "image",
        "embedding",
        "moderation",
        "search",
        "whisper",
        "codex",
        "preview",
        "live",
        "-pro",
        "deep-research",
        "oss",
        "chat-latest",
    ];
    let reasoning = matches!(id.as_bytes(), [b'o', b'1'..=b'9', ..]);
    let dated = id
        .split('-')
        .any(|part| part.len() == 4 && part.parse::<u32>().is_ok());
    (id.starts_with("gpt-") || reasoning) && !dated && !OTHER_USES.iter().any(|w| id.contains(w))
}

pub(crate) fn chat_body(request: &ChatRequest) -> Value {
    let system = request
        .system
        .iter()
        .map(|text| json!({"role": "system", "content": text.as_str()}));
    let turns = request.turns.iter().flat_map(messages);
    let mut body = json!({
        "model": request.model,
        "messages": system.chain(turns).collect::<Vec<_>>(),
        "stream": true,
    });
    if !request.tools.is_empty() {
        let tools = request.tools.iter().map(|tool| {
            json!({"type": "function", "function": {
                "name": tool.name,
                "description": tool.description.as_str(),
                "parameters": tool.input,
            }})
        });
        body["tools"] = tools.collect();
    }
    body
}

/// A turn, and before it one message for each answer of a tool.
fn messages(turn: &Turn) -> Vec<Value> {
    let answers = turn.answers.iter().map(|answer| {
        json!({"role": "tool", "tool_call_id": answer.id, "content": answer.text.as_str()})
    });
    let mut messages: Vec<Value> = answers.collect();
    let role = match turn.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    if !turn.calls.is_empty() {
        let calls = turn.calls.iter().map(|call| {
            json!({"id": call.id, "type": "function",
                "function": {"name": call.name, "arguments": call.input}})
        });
        messages.push(json!({
            "role": role,
            "content": turn.text.as_str(),
            "tool_calls": calls.collect::<Vec<_>>(),
        }));
    } else if turn.says_something() {
        messages.push(json!({"role": role, "content": turn.text.as_str()}));
    }
    messages
}

pub(crate) async fn send_chat(
    client: &Client,
    request: RequestBuilder,
    auth: &UpstreamAuth,
) -> Result<ChatStream, ProviderError> {
    let request = request.header("accept", HeaderValue::from_static("text/event-stream"));
    let response = client.stream(request, "text/event-stream", auth).await?;
    let decoder = SseDecoder::new(read_event, exposed(auth).cloned());
    Ok(chat_stream(response, decoder, client.timeouts().idle))
}

fn read_event(data: &Value, reply: &mut Reply) -> Result<(), ProviderError> {
    if let Some(usage) = data.get("usage").filter(|u| u.is_object()) {
        let count = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or_default();
        let cached = usage.pointer("/prompt_tokens_details/cached_tokens");
        *reply.usage() = crate::Usage {
            input: count("prompt_tokens"),
            output: count("completion_tokens"),
            cached: cached.and_then(Value::as_u64).unwrap_or_default(),
        };
    }
    // Azure opens with an event without choices, usage comes in another one.
    let Some(choice) = data.pointer("/choices/0") else {
        return Ok(());
    };
    match choice.pointer("/delta/content") {
        Some(Value::String(text)) => reply.text(text),
        // Mistral sends typed chunks when the model thinks out loud.
        Some(Value::Array(chunks)) => {
            for chunk in chunks.iter().filter(|c| c["type"] == "text") {
                reply.text(chunk["text"].as_str().unwrap_or_default());
            }
        }
        _ => {}
    }
    if let Some(text) = choice.pointer("/delta/refusal").and_then(Value::as_str) {
        reply.text(text);
        reply.stopped(FinishReason::Refused);
    }
    let calls = choice
        .pointer("/delta/tool_calls")
        .and_then(Value::as_array);
    for piece in calls.into_iter().flatten() {
        // A server that does not number its calls sends each of them whole.
        let place = piece["index"].as_u64().unwrap_or(reply.calls_so_far());
        let call = reply.call(place)?;
        if let Some(id) = piece["id"].as_str().filter(|id| !id.is_empty()) {
            id.clone_into(&mut call.id);
        }
        if let Some(name) = piece["function"]["name"].as_str() {
            call.name.push_str(name);
        }
        match &piece["function"]["arguments"] {
            Value::String(text) => call.input.push_str(text),
            input @ Value::Object(_) => call.input = input.to_string(),
            _ => {}
        }
    }
    match choice.get("finish_reason").and_then(Value::as_str) {
        None | Some("") => {}
        Some("stop") => reply.stopped(FinishReason::Complete),
        Some("tool_calls" | "function_call") => reply.stopped(FinishReason::Tools),
        Some("length" | "model_length") => reply.stopped(FinishReason::Length),
        Some("content_filter") => reply.stopped(FinishReason::Refused),
        Some("error") => return Err(ProviderError::Unavailable),
        Some(_) => reply.stopped(FinishReason::Other),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        answered, asked, client, collect, conversation, events, schema, with_a_tool, Canned, Mock,
    };
    use crate::{ChatEvent, Usage};

    fn provider(kind: ProviderKind, url: &str) -> OpenAi {
        let key = Secret::new("test-key");
        OpenAi::at(kind, client(), &format!("{url}/v1"), key)
    }

    async fn reply(events: &[&str]) -> (String, Result<ChatEvent, ProviderError>) {
        let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        let mock = Mock::start(vec![Canned::sse(&body)]).await;
        let provider = provider(ProviderKind::Openai, &mock.url);
        collect(provider.stream_chat(conversation("m")).await).await
    }

    fn done(reason: FinishReason, usage: Option<Usage>) -> Result<ChatEvent, ProviderError> {
        Ok(ChatEvent::Done { reason, usage })
    }

    #[tokio::test]
    async fn the_request_follows_each_dialect() {
        for kind in [
            ProviderKind::Openai,
            ProviderKind::Mistral,
            ProviderKind::Local,
        ] {
            let mock = Mock::start(vec![Canned::sse("data: [DONE]\n\n")]).await;
            let provider = provider(kind, &mock.url);
            let _ = collect(provider.stream_chat(conversation("gpt-6-luna")).await).await;
            let request = &mock.requests()[0];
            assert_eq!(request.line, "POST /v1/chat/completions");
            assert_eq!(request.header("authorization"), "Bearer test-key");
            let mut expected = json!({
                "model": "gpt-6-luna",
                "stream": true,
                "messages": [
                    {"role": "system", "content": "Be brief"},
                    {"role": "user", "content": "Hello PERSON_1"},
                    {"role": "assistant", "content": "Hi"},
                    {"role": "user", "content": "Bye"},
                ],
            });
            if kind != ProviderKind::Mistral {
                expected["stream_options"] = json!({"include_usage": true});
            }
            if kind == ProviderKind::Openai {
                expected["store"] = json!(false);
            }
            assert_eq!(request.json(), expected);
        }
    }

    #[tokio::test]
    async fn usage_comes_after_the_stop() {
        let (text, end) = reply(&[
            r#"{"choices":[],"prompt_filter_results":[]}"#,
            r#"{"choices":[{"delta":{"role":"assistant","content":""}}],"usage":null}"#,
            r#"{"choices":[{"delta":{"content":"Hel"}}]}"#,
            r#"{"choices":[{"delta":{"content":"lo"},"finish_reason":null}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3,
                "prompt_tokens_details":{"cached_tokens":8}}}"#
                .replace('\n', "")
                .as_str(),
            "[DONE]",
            "never read",
        ])
        .await;
        assert_eq!(text, "Hello");
        let usage = Usage {
            input: 12,
            output: 3,
            cached: 8,
        };
        assert_eq!(end, done(FinishReason::Complete, Some(usage)));
    }

    #[tokio::test]
    async fn every_ending_is_told_apart() {
        let stop = |reason: &str| {
            format!(r#"{{"choices":[{{"delta":{{"content":"x"}},"finish_reason":"{reason}"}}]}}"#)
        };
        for (reason, expected) in [
            ("stop", FinishReason::Complete),
            ("length", FinishReason::Length),
            ("model_length", FinishReason::Length),
            ("content_filter", FinishReason::Refused),
            ("tool_calls", FinishReason::Other),
        ] {
            // No `[DONE]`: some servers close the connection instead.
            let (text, end) = reply(&[&stop(reason)]).await;
            assert_eq!((text.as_str(), end), ("x", done(expected, None)));
        }
        let (text, end) = reply(&[r#"{"choices":[{"delta":{"content":"half"}}]}"#]).await;
        assert_eq!(text, "half");
        assert_eq!(end, Err(ProviderError::Interrupted));

        let (_, end) = reply(&[
            r#"{"choices":[{"delta":{"refusal":"No."}}]}"#,
            &stop("stop"),
        ])
        .await;
        assert_eq!(end, done(FinishReason::Refused, None));

        let (text, end) = reply(&[
            r#"{"choices":[{"delta":{"content":"a"}}]}"#,
            r#"{"error":{"message":"busy","type":"server_error"}}"#,
        ])
        .await;
        assert_eq!((text.as_str(), end), ("a", Err(ProviderError::Unavailable)));

        let (_, end) = reply(&["<html>"]).await;
        assert!(matches!(end, Err(ProviderError::Protocol(_))));
    }

    #[tokio::test]
    async fn mistral_thoughts_are_left_out() {
        let (text, _) = reply(&[
            r#"{"choices":[{"delta":{"content":[
                {"type":"thinking","thinking":[{"type":"text","text":"hmm"}]},
                {"type":"text","text":"42"}]}}]}"#
                .replace('\n', "")
                .as_str(),
            "[DONE]",
        ])
        .await;
        assert_eq!(text, "42");
    }

    #[tokio::test]
    async fn listings_only_keep_chat_models() {
        let openai = r#"{"data":[{"id":"gpt-6.2-sol"},{"id":"gpt-6-luna-2026-05-01"},
            {"id":"o3"},{"id":"gpt-image-2"},{"id":"text-embedding-3-small"},
            {"id":"gpt-5.5-pro"},{"id":"omni-moderation-latest"}]}"#;
        let mistral = r#"{"data":[
            {"id":"mistral-large-2512","name":"Large","capabilities":{"completion_chat":true}},
            {"id":"mistral-large-latest","capabilities":{"completion_chat":true}},
            {"id":"old","capabilities":{"completion_chat":true},"deprecation":"2026-01-01"},
            {"id":"mistral-embed","capabilities":{"completion_chat":false}}]}"#;
        let local = r#"{"data":[{"id":"qwen3:8b","object":"model"}]}"#;
        for (kind, body, expected) in [
            (ProviderKind::Openai, openai, vec!["gpt-6.2-sol", "o3"]),
            (ProviderKind::Mistral, mistral, vec!["mistral-large-2512"]),
            (ProviderKind::Local, local, vec!["qwen3:8b"]),
        ] {
            let mock = Mock::start(vec![Canned::json(200, body)]).await;
            let models = provider(kind, &mock.url).list_models().await.unwrap();
            let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
            assert_eq!(ids, expected);
            assert_eq!(mock.requests()[0].line, "GET /v1/models");
        }
    }

    #[tokio::test]
    async fn refusals_are_typed_and_never_quote_the_key() {
        let mock = Mock::start(vec![
            Canned::json(401, r#"{"error":{"message":"bad key test-key"}}"#),
            Canned::json(429, "{}").header("retry-after", "7"),
            Canned::json(400, r#"{"error":{"message":"odd test-key"}}"#),
            Canned::json(307, "").header("location", "http://127.0.0.1:1/"),
            Canned::json(200, "{}"),
        ])
        .await;
        let provider = provider(ProviderKind::Openai, &mock.url);
        let mut errors = Vec::new();
        for _ in 0..5 {
            let error = provider.stream_chat(conversation("m")).await.err().unwrap();
            assert!(!format!("{error} {error:?}").contains("test-key"));
            errors.push(error);
        }
        assert_eq!(errors[0], ProviderError::InvalidCredentials);
        let retry_after = Some(std::time::Duration::from_secs(7));
        assert_eq!(errors[1], ProviderError::RateLimited { retry_after });
        assert!(matches!(errors[2], ProviderError::Rejected { .. }));
        assert!(matches!(errors[3], ProviderError::Protocol(_)));
        assert!(matches!(errors[4], ProviderError::Protocol(_)));
    }

    #[tokio::test]
    async fn a_silent_provider_times_out_and_a_leaving_user_hangs_up() {
        use futures_util::StreamExt;
        let first = "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n";
        let stalled = Canned::sse(first).stalled();
        let mut mock = Mock::start(vec![stalled.clone(), stalled]).await;
        let provider = provider(ProviderKind::Openai, &mock.url);

        let (text, end) = collect(provider.stream_chat(conversation("m")).await).await;
        assert_eq!((text.as_str(), end), ("a", Err(ProviderError::Timeout)));
        mock.client_left().await;

        let mut stream = provider.stream_chat(conversation("m")).await.unwrap();
        assert_eq!(stream.next().await, Some(Ok(ChatEvent::Text("a".into()))));
        drop(stream);
        mock.client_left().await;
    }

    #[test]
    fn server_addresses_are_checked() {
        let parse = parse_base_url;
        assert_eq!(
            parse(" http://localhost:11434/v1/ ").unwrap(),
            "http://localhost:11434/v1"
        );
        for refused in [
            "localhost:11434",
            "ftp://example.com",
            "http://user:word@example.com/v1",
            "http://example.com/v1?key=1",
            "http://169.254.169.254/latest/",
        ] {
            assert!(parse(refused).is_err(), "{refused}");
        }
    }

    #[tokio::test]
    async fn a_tool_is_asked_for_and_answered() {
        // The first server cuts the input, the second sends whole calls, without
        // a number or an identifier, and says that the reply is complete.
        let pieces = [
            r#"{"choices":[{"delta":{"content":"Let me look."}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a1","type":"function",
                "function":{"name":"search_web","arguments":""}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,
                "function":{"arguments":"{\"query\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,
                "function":{"arguments":"\"PERSON_1\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        ];
        let whole = [
            r#"{"choices":[{"delta":{"content":"Let me look.","tool_calls":[{
                "function":{"name":"search_web","arguments":{"query":"PERSON_1"}}}]},
                "finish_reason":"stop"}]}"#,
        ];
        for (stream, id) in [(&pieces[..], "a1"), (&whole[..], "tv_call_0")] {
            let body: String = stream
                .iter()
                .map(|e| format!("data: {}\n\n", e.replace('\n', "")))
                .collect();
            let done = Canned::sse("data: [DONE]\n\n");
            let mock = Mock::start(vec![Canned::sse(&(body + "data: [DONE]\n\n")), done]).await;
            let provider = provider(ProviderKind::Local, &mock.url);
            let events = events(provider.stream_chat(with_a_tool("m")).await).await;
            let turn = asked(&events);
            assert_eq!(turn.calls[0].input, r#"{"query":"PERSON_1"}"#);
            let _ = provider.stream_chat(answered("m", turn)).await.unwrap();
            let sent = mock.requests();
            assert_eq!(
                sent[0].json()["tools"],
                json!([{"type": "function", "function": {"name": "search_web",
                    "description": "Search the web", "parameters": schema()}}])
            );
            assert_eq!(
                sent[1].json()["messages"],
                json!([
                    {"role": "user", "content": "Hello PERSON_1"},
                    {"role": "assistant", "content": "Let me look.", "tool_calls": [
                        {"id": id, "type": "function", "function":
                            {"name": "search_web", "arguments": r#"{"query":"PERSON_1"}"#}}]},
                    {"role": "tool", "tool_call_id": id, "content": "nothing"},
                ])
            );
        }
    }
}
