//! The Claude Messages API, shared with Vertex AI.

use async_trait::async_trait;
use reqwest::RequestBuilder;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::{exposed, Client};
use crate::stream::{chat_stream, Reply, SseDecoder};
use crate::{
    ChatEvent, ChatRequest, ChatStream, FinishReason, Model, Provider, ProviderError, ProviderKind,
    Role, Secret, Turn, UpstreamAuth, WebSource,
};

const API: &str = "https://api.anthropic.com";
pub(crate) const VERSION: &str = "2026-10-21";
/// The API requires a limit. Every current model accepts this one, and it
/// leaves room for hidden reasoning before a long answer.
const MAX_TOKENS: u32 = 32_000;

pub(crate) struct Anthropic {
    client: Client,
    base: String,
    key: Secret,
}

impl Anthropic {
    pub(crate) fn new(client: Client, key: Secret) -> Self {
        Self::at(client, API, key)
    }

    pub(crate) fn at(client: Client, base: &str, key: Secret) -> Self {
        Self {
            client,
            base: base.to_owned(),
            key,
        }
    }
}

#[async_trait]
impl Provider for Anthropic {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Claude
    }

    fn base_url(&self) -> Option<&str> {
        Some(&self.base)
    }

    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        Ok(UpstreamAuth::Header {
            name: "x-api-key".to_owned(),
            value: self.key.clone(),
        })
    }

    async fn verify(&self) -> Result<(), ProviderError> {
        self.list_models().await.map(drop)
    }

    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        #[derive(Deserialize)]
        struct Listing {
            data: Vec<Listed>,
        }
        #[derive(Deserialize)]
        struct Listed {
            id: String,
            display_name: Option<String>,
        }
        let url = format!("{}/v1/models?limit=1000", self.base);
        let auth = self.upstream_auth().await?;
        let request = self.client.cloud().get(url);
        let request = request.header("anthropic-version", VERSION);
        let listing: Listing = self.client.json_as(request, &auth).await?;
        let models = listing.data.into_iter();
        Ok(models.map(|m| Model::new(m.id, m.display_name)).collect())
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        let mut body = message_body(&request);
        body["model"] = json!(request.model);
        let url = format!("{}/v1/messages", self.base);
        let auth = self.upstream_auth().await?;
        let waiting = waiting_queries(&request);
        let request = self.client.cloud().post(url).json(&body);
        let request = request.header("anthropic-version", VERSION);
        send_message(&self.client, request, &auth, waiting).await
    }
}

/// At most this many searches of the provider in one go.
const MAX_SEARCHES: usize = 5;

/// The request without its model, which Vertex wants in the address.
pub(crate) fn message_body(request: &ChatRequest) -> Value {
    let answered = answered_searches(request);
    let turns = request.turns.iter().map(|turn| {
        let role = match turn.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        // A search that still waits is refused when its tool is not offered
        // any more: it is then left out, and never made.
        let gone = |block: &Value| request.searches == 0 && waits(block, &answered);
        json!({"role": role, "content": content(turn, gone)})
    });
    let mut body = json!({
        "max_tokens": MAX_TOKENS,
        "messages": turns.collect::<Vec<_>>(),
        "stream": true,
        // A conversation is sent again in full at each turn: the cache makes
        // the repeated part cheaper.
        "cache_control": {"type": "ephemeral"},
    });
    if let Some(system) = &request.system {
        body["system"] = json!(system.as_str());
    }
    let mut tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            json!({"name": tool.name, "description": tool.description.as_str(),
                "input_schema": tool.input})
        })
        .collect();
    if request.searches > 0 {
        // The version without code execution, the only one Vertex has.
        tools.push(json!({"type": "web_search_20250305", "name": "web_search",
            "max_uses": request.searches.min(MAX_SEARCHES)}));
    }
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    body
}

/// Identifiers of the searches whose result came, whatever the turn.
fn answered_searches(request: &ChatRequest) -> Vec<&Value> {
    let blocks = request.turns.iter().flat_map(|turn| &turn.trace.0);
    let results = blocks.filter(|block| block["type"] == "web_search_tool_result");
    results.map(|block| &block["tool_use_id"]).collect()
}

/// When the model asks for a search and for one of our tools together,
/// Anthropic only searches once our answer comes, with the next request.
fn waits(block: &Value, answered: &[&Value]) -> bool {
    block["type"] == "server_tool_use" && !answered.contains(&&block["id"])
}

/// What the searches that wait are about: their results come with the next
/// reply, which only names them by their identifiers.
pub(crate) fn waiting_queries(request: &ChatRequest) -> Vec<(String, String)> {
    let answered = answered_searches(request);
    let blocks = request.turns.iter().flat_map(|turn| &turn.trace.0);
    let waiting = blocks.filter(|block| waits(block, &answered));
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    waiting
        .map(|block| (text(&block["id"]), text(&block["input"]["query"])))
        .collect()
}

fn content(turn: &Turn, gone: impl Fn(&Value) -> bool) -> Value {
    if !turn.trace.0.is_empty() {
        let kept = turn.trace.0.iter().filter(|block| !gone(block));
        return json!(kept.collect::<Vec<_>>());
    }
    if turn.calls.is_empty() && turn.answers.is_empty() {
        return json!(turn.text.as_str());
    }
    let mut parts: Vec<Value> = turn
        .answers
        .iter()
        .map(|answer| {
            json!({"type": "tool_result", "tool_use_id": answer.id,
                "content": answer.text.as_str(), "is_error": answer.failed})
        })
        .collect();
    if turn.says_something() {
        parts.push(json!({"type": "text", "text": turn.text.as_str()}));
    }
    parts.extend(turn.calls.iter().map(|call| {
        let input: Value = serde_json::from_str(&call.input).unwrap_or_else(|_| json!({}));
        json!({"type": "tool_use", "id": call.id, "name": call.name, "input": input})
    }));
    json!(parts)
}

pub(crate) async fn send_message(
    client: &Client,
    request: RequestBuilder,
    auth: &UpstreamAuth,
    waiting: Vec<(String, String)>,
) -> Result<ChatStream, ProviderError> {
    let response = client.stream(request, "text/event-stream", auth).await?;
    let decoder = SseDecoder::new(read_event, exposed(auth).cloned()).waiting(waiting);
    Ok(chat_stream(response, decoder, client.timeouts().idle))
}

fn read_event(data: &Value, reply: &mut Reply) -> Result<(), ProviderError> {
    match data["type"].as_str() {
        Some("message_start") => read_usage(&data["message"]["usage"], reply),
        Some("content_block_start") => {
            let place = data["index"].as_u64().unwrap_or_default();
            let block = &data["content_block"];
            if block["type"] == "web_search_tool_result" {
                read_search(block, reply);
            }
            reply.open_block(place, block.clone())?;
        }
        Some("content_block_delta") => read_delta(data, reply),
        Some("content_block_stop") => close_block(data["index"].as_u64(), reply)?,
        Some("message_delta") => {
            read_usage(&data["usage"], reply);
            match data["delta"]["stop_reason"].as_str() {
                None => {}
                Some("end_turn" | "stop_sequence") => reply.stopped(FinishReason::Complete),
                Some("max_tokens" | "model_context_window_exceeded") => {
                    reply.stopped(FinishReason::Length);
                }
                Some("tool_use") => reply.stopped(FinishReason::Tools),
                Some("pause_turn") => reply.stopped(FinishReason::Paused),
                Some("refusal") => reply.stopped(FinishReason::Refused),
                Some(_) => reply.stopped(FinishReason::Other),
            }
        }
        Some("message_stop") => reply.ended(),
        _ => {}
    }
    Ok(())
}

fn read_delta(data: &Value, reply: &mut Reply) {
    let delta = &data["delta"];
    let piece = |key: &str| delta[key].as_str().unwrap_or_default();
    if delta["type"] == "text_delta" {
        reply.text(piece("text"));
    }
    let Some(block) = reply.block(data["index"].as_u64().unwrap_or_default()) else {
        return;
    };
    let field = match delta["type"].as_str() {
        Some("text_delta") => "text",
        Some("thinking_delta") => "thinking",
        Some("signature_delta") => "signature",
        Some("input_json_delta") => {
            block.json.push_str(piece("partial_json"));
            return;
        }
        Some("citations_delta") => {
            if !block.value["citations"].is_array() {
                block.value["citations"] = json!([]);
            }
            if let Some(citations) = block.value["citations"].as_array_mut() {
                citations.push(delta["citation"].clone());
            }
            return;
        }
        _ => return,
    };
    let mut text = block.value[field].as_str().unwrap_or_default().to_owned();
    text.push_str(piece(field));
    block.value[field] = json!(text);
}

/// A part is whole: what the model asks for can be read.
fn close_block(place: Option<u64>, reply: &mut Reply) -> Result<(), ProviderError> {
    let place = place.unwrap_or_default();
    let Some(block) = reply.block(place) else {
        return Ok(());
    };
    if !block.json.is_empty() {
        block.value["input"] = serde_json::from_str(&block.json)
            .map_err(|_| ProviderError::Protocol("the input of a tool is not JSON"))?;
    }
    let value = block.value.clone();
    match value["type"].as_str() {
        Some("tool_use") => {
            let call = reply.call(place)?;
            call.id = value["id"].as_str().unwrap_or_default().to_owned();
            call.name = value["name"].as_str().unwrap_or_default().to_owned();
            call.input = value["input"].to_string();
        }
        // An empty text is refused when it is sent back.
        Some("text") if value["text"].as_str().is_none_or(|t| t.trim().is_empty()) => {
            reply.drop_block(place);
        }
        _ => {}
    }
    Ok(())
}

/// The result of a search made by Anthropic. It names the question it answers.
fn read_search(block: &Value, reply: &mut Reply) {
    let question = reply.blocks().find(|b| b["id"] == block["tool_use_id"]);
    let query = question.and_then(|b| b["input"]["query"].as_str());
    let query = query.or_else(|| reply.waiting(block["tool_use_id"].as_str()?));
    let found = block["content"].as_array();
    let sources = found.into_iter().flatten().filter_map(|page| {
        Some(WebSource {
            title: page["title"].as_str().unwrap_or_default().to_owned(),
            url: page["url"].as_str()?.to_owned(),
        })
    });
    let event = ChatEvent::Searched {
        query: query.unwrap_or_default().to_owned(),
        sources: sources.collect(),
        failed: found.is_none(),
    };
    reply.searched(event);
}

/// Counts are cumulative. Anthropic leaves cached tokens out of
/// `input_tokens`.
fn read_usage(usage: &Value, reply: &mut Reply) {
    if let Some(input) = usage["input_tokens"].as_u64() {
        let read = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
        let written = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        reply.usage().input = input + read + written;
        reply.usage().cached = read;
    }
    if let Some(output) = usage["output_tokens"].as_u64() {
        reply.usage().output = output;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        answered, asked, client, collect, conversation, events, schema, with_a_tool, Canned, Mock,
    };
    use crate::{ChatEvent, Usage};

    const START: &str = r#"{"type":"message_start","message":{"usage":{"input_tokens":5,
        "cache_read_input_tokens":100,"cache_creation_input_tokens":20,"output_tokens":1}}}"#;

    async fn reply(events: &[&str]) -> (String, Result<ChatEvent, ProviderError>, Mock) {
        let body: String = events
            .iter()
            .map(|e| format!("event: x\ndata: {}\n\n", e.replace('\n', "")))
            .collect();
        let mock = Mock::start(vec![Canned::sse(&body)]).await;
        let provider = Anthropic::at(client(), &mock.url, Secret::new("test-key"));
        let reply = provider.stream_chat(conversation("claude-opus-5-5")).await;
        let (text, end) = collect(reply).await;
        (text, end, mock)
    }

    #[tokio::test]
    async fn a_full_exchange() {
        let (text, end, mock) = reply(&[
            START,
            r#"{"type":"content_block_start","content_block":{"type":"thinking","thinking":""}}"#,
            r#"{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}"#,
            r#"{"type":"ping"}"#,
            r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hel"}}"#,
            r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"lo"}}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},
                "usage":{"output_tokens":9}}"#,
            r#"{"type":"message_stop"}"#,
        ])
        .await;
        assert_eq!(text, "Hello");
        assert_eq!(
            end,
            Ok(ChatEvent::Done {
                reason: FinishReason::Complete,
                usage: Some(Usage {
                    input: 125,
                    output: 9,
                    cached: 100
                }),
            })
        );
        let request = &mock.requests()[0];
        assert_eq!(request.line, "POST /v1/messages");
        assert_eq!(request.header("x-api-key"), "test-key");
        assert_eq!(request.header("anthropic-version"), "2026-10-21");
        assert_eq!(
            request.json(),
            json!({
                "model": "claude-opus-5-5",
                "max_tokens": 32000,
                "stream": true,
                "cache_control": {"type": "ephemeral"},
                "system": "Be brief",
                "messages": [
                    {"role": "user", "content": "Hello PERSON_1"},
                    {"role": "assistant", "content": "Hi"},
                    {"role": "user", "content": "Bye"},
                ],
            })
        );
    }

    #[tokio::test]
    async fn endings_and_failures() {
        for (stop, expected) in [
            ("max_tokens", FinishReason::Length),
            ("model_context_window_exceeded", FinishReason::Length),
            ("refusal", FinishReason::Refused),
            ("pause_turn", FinishReason::Other),
        ] {
            let stop = format!(r#"{{"type":"message_delta","delta":{{"stop_reason":"{stop}"}}}}"#);
            let (_, end, _) = reply(&[&stop, r#"{"type":"message_stop"}"#]).await;
            let usage = None;
            assert_eq!(
                end,
                Ok(ChatEvent::Done {
                    reason: expected,
                    usage
                })
            );
        }
        let (_, end, _) = reply(&[START]).await;
        assert_eq!(end, Err(ProviderError::Interrupted));
        let (_, end, _) = reply(&[
            START,
            r#"{"type":"error","error":{"type":"overloaded_error","message":"x"}}"#,
        ])
        .await;
        assert_eq!(end, Err(ProviderError::Unavailable));
    }

    #[tokio::test]
    async fn listing() {
        let body = r#"{"data":[{"id":"claude-opus-5-5","display_name":"Claude Opus 5.5"}]}"#;
        let mock = Mock::start(vec![Canned::json(200, body)]).await;
        let provider = Anthropic::at(client(), &mock.url, Secret::new("test-key"));
        let models = provider.list_models().await.unwrap();
        assert_eq!(models[0].label, "Claude Opus 5.5");
        assert_eq!(mock.requests()[0].line, "GET /v1/models?limit=1000");
    }

    #[tokio::test]
    async fn a_tool_is_asked_for_and_answered() {
        let body: String = [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"s1"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"search_web","input":{}}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"query\": \"PER"}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"SON_1\"}"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
            r#"{"type":"message_stop"}"#,
        ]
        .iter()
        .map(|e| format!("data: {e}\n\n"))
        .collect();
        let mock = Mock::start(vec![Canned::sse(&body), Canned::sse("")]).await;
        let provider = Anthropic::at(client(), &mock.url, Secret::new("test-key"));
        let events = events(provider.stream_chat(with_a_tool("claude-opus-5-5")).await).await;
        let turn = asked(&events);
        assert_eq!(turn.calls[0].input, r#"{"query":"PERSON_1"}"#);
        let _ = provider
            .stream_chat(answered("claude-opus-5-5", turn))
            .await;
        let sent = mock.requests();
        assert_eq!(
            sent[0].json()["tools"],
            json!([{"name": "search_web", "description": "Search the web",
                "input_schema": schema()}])
        );
        // The signed reasoning goes back as it came, the empty text does not.
        assert_eq!(
            sent[1].json()["messages"],
            json!([
                {"role": "user", "content": "Hello PERSON_1"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "hm", "signature": "s1"},
                    {"type": "tool_use", "id": "t1", "name": "search_web",
                        "input": {"query": "PERSON_1"}}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1",
                    "content": "nothing", "is_error": false}]},
            ])
        );
    }

    #[tokio::test]
    async fn anthropic_searches_by_itself_and_may_pause() {
        let body: String = [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"s1","name":"web_search","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"rates\"}"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"web_search_tool_result","tool_use_id":"s1","content":[{"type":"web_search_result","title":"Rates","url":"https://example.com/r","encrypted_content":"x"}]}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"pause_turn"}}"#,
            r#"{"type":"message_stop"}"#,
        ]
        .iter()
        .map(|e| format!("data: {e}\n\n"))
        .collect();
        let mock = Mock::start(vec![Canned::sse(&body), Canned::sse("")]).await;
        let provider = Anthropic::at(client(), &mock.url, Secret::new("test-key"));
        let request = conversation("claude-opus-5-5").with_provider_search(12);
        let events = events(provider.stream_chat(request).await).await;
        let [ChatEvent::Searched {
            query,
            sources,
            failed,
        }, ChatEvent::Asked(turn), _] = &events[..]
        else {
            panic!("{events:?}");
        };
        assert_eq!((query.as_str(), *failed), ("rates", false));
        assert_eq!(sources[0].url, "https://example.com/r");
        let question = Turn::user(crate::SafeText::from_source_code("Hello"));
        let next = ChatRequest::new("m", None, vec![question, turn.clone()]).unwrap();
        let _ = provider.stream_chat(next).await;
        let sent = mock.requests();
        assert_eq!(
            sent[0].json()["tools"],
            json!([{"type": "web_search_20250305", "name": "web_search", "max_uses": 5}])
        );
        let back = &sent[1].json()["messages"][1]["content"];
        assert_eq!(back[0]["input"], json!({"query": "rates"}));
        assert_eq!(back[1]["content"][0]["encrypted_content"], "x");
    }

    /// What the documentation of the API says of a search that waits: "a
    /// resume request that no longer defines the waiting server tool fails".
    fn refuses_a_lost_search(request: &crate::testing::Received) -> Option<Canned> {
        let body = request.json();
        let offered = body["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == "web_search"));
        let messages = body["messages"].as_array().unwrap().iter();
        let blocks = messages.filter_map(|message| message["content"].as_array());
        let blocks: Vec<&Value> = blocks.flatten().collect();
        let made = |block: &&&Value| block["type"] == "web_search_tool_result";
        let results: Vec<&Value> = blocks
            .iter()
            .filter(made)
            .map(|b| &b["tool_use_id"])
            .collect();
        let lost = blocks
            .iter()
            .any(|b| b["type"] == "server_tool_use" && !results.contains(&&b["id"]));
        (lost && !offered).then(|| {
            Canned::json(
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":
                    "... but no `web_search` tool was provided"}}"#,
            )
        })
    }

    /// Claude asks for a search and for one of our tools together.
    fn both_at_once() -> Canned {
        let body: String = [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":"Both."}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"server_tool_use","id":"s1","name":"web_search","input":{}}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"rates\"}"}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"run_code","input":{}}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
            r#"{"type":"message_stop"}"#,
        ]
        .iter()
        .map(|e| format!("data: {e}\n\n"))
        .collect();
        Canned::sse(&body)
    }

    const ENDS: &str = "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\
        \"end_turn\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";

    #[tokio::test]
    async fn a_search_that_waits_is_left_out_once_searching_is_closed() {
        let replies = vec![both_at_once(), Canned::sse(ENDS)];
        let mock = Mock::strict(replies, refuses_a_lost_search).await;
        let provider = Anthropic::at(client(), &mock.url, Secret::new("test-key"));
        let first = with_a_tool("m").with_provider_search(5);
        let turn = asked(&events(provider.stream_chat(first).await).await);
        // A program answered: the search of the provider is closed.
        let end = provider.stream_chat(answered("m", turn)).await;
        let (_, end) = collect(end).await;
        assert!(end.is_ok(), "{end:?}");
        let sent = mock.requests()[1].json();
        assert_eq!(sent["tools"], Value::Null, "still closed");
        let back = sent["messages"][1]["content"].to_string();
        assert!(!back.contains("rates") && back.contains("Both."), "{back}");
    }

    #[tokio::test]
    async fn a_search_that_waits_is_made_when_searching_is_open() {
        let result = r#"{"type":"content_block_start","index":0,"content_block":{"type":"web_search_tool_result","tool_use_id":"s1","content":[]}}"#;
        let next = format!("data: {result}\n\n{ENDS}");
        let replies = vec![both_at_once(), Canned::sse(&next), Canned::sse(ENDS)];
        let mock = Mock::strict(replies, refuses_a_lost_search).await;
        let provider = Anthropic::at(client(), &mock.url, Secret::new("test-key"));
        let first = with_a_tool("m").with_provider_search(5);
        let turn = asked(&events(provider.stream_chat(first).await).await);
        let again = answered("m", turn).with_provider_search(4);
        let events = events(provider.stream_chat(again).await).await;
        let ChatEvent::Searched { query, .. } = &events[0] else {
            panic!("{events:?}");
        };
        assert_eq!(query, "rates", "known from the turn before");
    }
}
