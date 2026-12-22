//! The Gemini API of Google AI Studio.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::Client;
use crate::stream::{chat_stream, Reply, SseDecoder, UNNAMED};
use crate::{
    ChatEvent, ChatRequest, ChatStream, FinishReason, Model, Provider, ProviderError, ProviderKind,
    Role, Secret, Turn, UpstreamAuth, Usage, WebSource,
};

const API: &str = "https://generativelanguage.googleapis.com";

pub(crate) struct Gemini {
    client: Client,
    base: String,
    key: Secret,
}

impl Gemini {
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
impl Provider for Gemini {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Gemini
    }

    fn base_url(&self) -> Option<&str> {
        Some(&self.base)
    }

    /// The key goes in a header: in the address it would end up in logs.
    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        Ok(UpstreamAuth::Header {
            name: "x-goog-api-key".to_owned(),
            value: self.key.clone(),
        })
    }

    async fn verify(&self) -> Result<(), ProviderError> {
        self.list_models().await.map(drop)
    }

    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        const OTHER_USES: [&str; 8] = [
            "embedding",
            "image",
            "tts",
            "audio",
            "live",
            "robotics",
            "computer-use",
            "-latest",
        ];
        #[derive(Deserialize)]
        struct Listing {
            #[serde(default)]
            models: Vec<Listed>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Listed {
            name: String,
            display_name: Option<String>,
            #[serde(default)]
            supported_generation_methods: Vec<String>,
        }
        let url = format!("{}/v1beta/models?pageSize=1000", self.base);
        let auth = self.upstream_auth().await?;
        let request = self.client.cloud().get(url);
        let listing: Listing = self.client.json_as(request, &auth).await?;
        let models = listing.models.into_iter().filter_map(|m| {
            let id = m.name.strip_prefix("models/")?;
            let methods = &m.supported_generation_methods;
            let chats = id.starts_with("gemini-")
                && methods.iter().any(|m| m == "generateContent")
                && !OTHER_USES.iter().any(|w| id.contains(w));
            chats.then(|| Model::new(id, m.display_name))
        });
        Ok(models.collect())
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        let model = &request.model;
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
        if !model.chars().all(plain) {
            return Err(ProviderError::ModelNotFound);
        }
        let url = format!(
            "{}/v1beta/models/{model}:streamGenerateContent?alt=sse",
            self.base
        );
        let body = content_body(&request);
        let auth = self.upstream_auth().await?;
        let request = self.client.cloud().post(url).json(&body);
        let response = self
            .client
            .stream(request, "text/event-stream", &auth)
            .await?;
        let decoder = SseDecoder::new(read_event, Some(self.key.clone()));
        Ok(chat_stream(response, decoder, self.client.timeouts().idle))
    }
}

fn content_body(request: &ChatRequest) -> Value {
    let turns = request.turns.iter().map(|turn| {
        let role = match turn.role {
            Role::User => "user",
            Role::Assistant => "model",
        };
        json!({"role": role, "parts": parts(turn)})
    });
    let mut body = json!({"contents": turns.collect::<Vec<_>>()});
    if let Some(system) = &request.system {
        body["systemInstruction"] = json!({"parts": [{"text": system.as_str()}]});
    }
    if !request.tools.is_empty() {
        let tools = request.tools.iter().map(|tool| {
            // The older field only knows a part of JSON Schema.
            let field = if is_simple(&tool.input) {
                "parameters"
            } else {
                "parametersJsonSchema"
            };
            json!({"name": tool.name, "description": tool.description.as_str(),
                field: tool.input})
        });
        body["tools"] = json!([{"functionDeclarations": tools.collect::<Vec<_>>()}]);
    } else if request.searches > 0 {
        // Gemini refuses its own search next to other tools.
        body["tools"] = json!([{"google_search": {}}]);
    }
    body
}

/// Objects of described texts, and nothing more.
fn is_simple(schema: &Value) -> bool {
    let known = |word: &String| ["type", "properties", "required"].contains(&word.as_str());
    let plain = |field: &Value| {
        let words = field.as_object();
        words.is_some_and(|words| words.keys().all(|w| w == "type" || w == "description"))
            && field["type"].is_string()
    };
    schema
        .as_object()
        .is_some_and(|words| words.keys().all(known))
        && schema["properties"]
            .as_object()
            .is_some_and(|fields| fields.values().all(plain))
}

fn parts(turn: &Turn) -> Vec<Value> {
    if !turn.trace.0.is_empty() {
        return turn.trace.0.clone();
    }
    let mut parts: Vec<Value> = turn
        .answers
        .iter()
        .map(|answer| {
            let key = if answer.failed { "error" } else { "result" };
            let mut part = json!({"name": answer.name, "response": {key: answer.text.as_str()}});
            if !answer.id.starts_with(UNNAMED) {
                part["id"] = json!(answer.id);
            }
            json!({"functionResponse": part})
        })
        .collect();
    if turn.says_something() {
        parts.push(json!({"text": turn.text.as_str()}));
    }
    parts.extend(turn.calls.iter().map(|call| {
        let input: Value = serde_json::from_str(&call.input).unwrap_or_else(|_| json!({}));
        json!({"functionCall": {"name": call.name, "args": input}})
    }));
    parts
}

/// Keeps a part as it came: it may carry a signature to send back. A long reply
/// is made of many parts of plain text, joined into one.
fn keep(part: &Value, reply: &mut Reply) -> Result<(), ProviderError> {
    let plain = |part: &Value| part.as_object().is_some_and(|p| p.len() == 1);
    let place = reply.blocks_so_far();
    if let Some(last) = place.checked_sub(1).and_then(|last| reply.block(last)) {
        if plain(part) && plain(&last.value) {
            if let (Some(more), Some(Value::String(text))) =
                (part["text"].as_str(), last.value.get_mut("text"))
            {
                text.push_str(more);
                return Ok(());
            }
        }
    }
    reply.open_block(place, part.clone())
}

/// What Gemini searched by itself comes once, at the end of the reply.
fn read_search(grounding: &Value, reply: &mut Reply) {
    let list = |key: &str| grounding[key].as_array().into_iter().flatten();
    let queries: Vec<&str> = list("webSearchQueries").filter_map(Value::as_str).collect();
    let sources = list("groundingChunks").filter_map(|chunk| {
        Some(WebSource {
            title: chunk["web"]["title"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            url: chunk["web"]["uri"].as_str()?.to_owned(),
        })
    });
    let sources: Vec<WebSource> = sources.collect();
    if !queries.is_empty() || !sources.is_empty() {
        reply.searched(ChatEvent::Searched {
            query: queries.join(" / "),
            sources,
            failed: false,
        });
    }
}

fn read_event(data: &Value, reply: &mut Reply) -> Result<(), ProviderError> {
    let usage = &data["usageMetadata"];
    if usage.is_object() {
        let count = |key: &str| usage[key].as_u64().unwrap_or_default();
        *reply.usage() = Usage {
            input: count("promptTokenCount") + count("toolUsePromptTokenCount"),
            output: count("candidatesTokenCount") + count("thoughtsTokenCount"),
            cached: count("cachedContentTokenCount"),
        };
    }
    if data["promptFeedback"]["blockReason"].is_string() {
        reply.stopped(FinishReason::Refused);
        return Ok(());
    }
    let candidate = &data["candidates"][0];
    for part in candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if part["thought"] != true {
            reply.text(part["text"].as_str().unwrap_or_default());
        }
        if let Some(asked) = part.get("functionCall") {
            let call = reply.call(reply.calls_so_far())?;
            if let Some(id) = asked["id"].as_str().filter(|id| !id.is_empty()) {
                id.clone_into(&mut call.id);
            }
            call.name = asked["name"].as_str().unwrap_or_default().to_owned();
            let input = asked.get("args").filter(|args| args.is_object());
            call.input = input.map_or_else(|| "{}".to_owned(), Value::to_string);
        }
        keep(part, reply)?;
    }
    read_search(&candidate["groundingMetadata"], reply);
    match candidate["finishReason"].as_str() {
        None | Some("FINISH_REASON_UNSPECIFIED") => {}
        Some("STOP") => reply.stopped(FinishReason::Complete),
        Some("MAX_TOKENS" | "CONTINUATION") => reply.stopped(FinishReason::Length),
        Some("OTHER" | "LANGUAGE") => reply.stopped(FinishReason::Other),
        Some(reason) if reason.contains("TOOL") || reason.contains("FUNCTION") => {
            reply.stopped(FinishReason::Other);
        }
        // SAFETY, RECITATION, BLOCKLIST, PROHIBITED_CONTENT, SPII and others.
        Some(_) => reply.stopped(FinishReason::Refused),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        answered, asked, client, collect, conversation, events, schema, with_a_tool, Canned, Mock,
    };
    use crate::ChatEvent;

    async fn reply(events: &[&str]) -> (String, Result<ChatEvent, ProviderError>, Mock) {
        let body: String = events
            .iter()
            .map(|e| format!("data: {}\r\n\r\n", e.replace('\n', "")))
            .collect();
        let mock = Mock::start(vec![Canned::sse(&body)]).await;
        let provider = Gemini::at(client(), &mock.url, Secret::new("test-key"));
        let reply = provider.stream_chat(conversation("gemini-4-neon")).await;
        let (text, end) = collect(reply).await;
        (text, end, mock)
    }

    #[tokio::test]
    async fn a_full_exchange() {
        let (text, end, mock) = reply(&[
            r#"{"candidates":[{"content":{"parts":[{"text":"hm","thought":true},
                {"text":"Hel"}]}}],"usageMetadata":{"promptTokenCount":10}}"#,
            r#"{"candidates":[{"content":{"parts":[{"text":"lo"}]},"finishReason":"STOP"}],
                "usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":2,
                "thoughtsTokenCount":5,"cachedContentTokenCount":4}}"#,
        ])
        .await;
        assert_eq!(text, "Hello");
        assert_eq!(
            end,
            Ok(ChatEvent::Done {
                reason: FinishReason::Complete,
                usage: Some(Usage {
                    input: 10,
                    output: 7,
                    cached: 4
                }),
            })
        );
        let request = &mock.requests()[0];
        assert_eq!(
            request.line,
            "POST /v1beta/models/gemini-4-neon:streamGenerateContent?alt=sse"
        );
        assert_eq!(request.header("x-goog-api-key"), "test-key");
        assert_eq!(
            request.json(),
            json!({
                "systemInstruction": {"parts": [{"text": "Be brief"}]},
                "contents": [
                    {"role": "user", "parts": [{"text": "Hello PERSON_1"}]},
                    {"role": "model", "parts": [{"text": "Hi"}]},
                    {"role": "user", "parts": [{"text": "Bye"}]},
                ],
            })
        );
    }

    #[tokio::test]
    async fn blocked_replies_are_refusals() {
        for event in [
            r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#,
            r#"{"candidates":[{"finishReason":"PROHIBITED_CONTENT"}]}"#,
        ] {
            let (_, end, _) = reply(&[event]).await;
            let reason = FinishReason::Refused;
            assert_eq!(
                end,
                Ok(ChatEvent::Done {
                    reason,
                    usage: None
                })
            );
        }
        let (_, end, _) = reply(&[r#"{"candidates":[{"content":{"parts":[]}}]}"#]).await;
        assert_eq!(end, Err(ProviderError::Interrupted));
    }

    #[tokio::test]
    async fn listing() {
        let body = r#"{"models":[
            {"name":"models/gemini-4-neon","displayName":"Gemini 4 Neon",
             "supportedGenerationMethods":["generateContent"]},
            {"name":"models/gemini-4-image","supportedGenerationMethods":["generateContent"]},
            {"name":"models/gemini-embedding-2","supportedGenerationMethods":["embedContent"]}]}"#;
        let mock = Mock::start(vec![Canned::json(200, body)]).await;
        let provider = Gemini::at(client(), &mock.url, Secret::new("test-key"));
        let models = provider.list_models().await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(
            models[0],
            Model::new("gemini-4-neon", Some("Gemini 4 Neon".into()))
        );
    }

    #[tokio::test]
    async fn a_tool_is_asked_for_and_answered() {
        let body = concat!(
            r#"data: {"candidates":[{"content":{"parts":[{"text":"Let "},{"text":"me"}]}}]}"#,
            "\r\n\r\n",
            r#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"name":"search_web","#,
            r#""args":{"query":"PERSON_1"}},"thoughtSignature":"s1"}]},"finishReason":"STOP"}]}"#,
            "\r\n\r\n"
        );
        let mock = Mock::start(vec![Canned::sse(body), Canned::sse("")]).await;
        let provider = Gemini::at(client(), &mock.url, Secret::new("test-key"));
        let events = events(provider.stream_chat(with_a_tool("gemini-4-neon")).await).await;
        let turn = asked(&events);
        assert_eq!(turn.calls[0].input, r#"{"query":"PERSON_1"}"#);
        let _ = provider.stream_chat(answered("gemini-4-neon", turn)).await;
        let sent = mock.requests();
        assert_eq!(
            sent[0].json()["tools"],
            json!([{"functionDeclarations": [{"name": "search_web",
                "description": "Search the web", "parameters": schema()}]}])
        );
        assert_eq!(
            sent[1].json()["contents"],
            json!([
                {"role": "user", "parts": [{"text": "Hello PERSON_1"}]},
                {"role": "model", "parts": [{"text": "Let me"}, {"thoughtSignature": "s1",
                    "functionCall": {"name": "search_web", "args": {"query": "PERSON_1"}}}]},
                {"role": "user", "parts": [{"functionResponse":
                    {"name": "search_web", "response": {"result": "nothing"}}}]},
            ])
        );
    }

    #[tokio::test]
    async fn google_searches_by_itself() {
        let body = concat!(
            r#"data: {"candidates":[{"content":{"parts":[{"text":"2%"}]},"finishReason":"STOP","#,
            r#""groundingMetadata":{"webSearchQueries":["rates"],"groundingChunks":"#,
            r#"[{"web":{"uri":"https://example.com/r","title":"Rates"}}]}}]}"#,
            "\r\n\r\n"
        );
        let mock = Mock::start(vec![Canned::sse(body)]).await;
        let provider = Gemini::at(client(), &mock.url, Secret::new("test-key"));
        let request = conversation("gemini-4-neon").with_provider_search(5);
        let events = events(provider.stream_chat(request).await).await;
        let [ChatEvent::Text(_), ChatEvent::Searched { query, sources, .. }, ChatEvent::Done { .. }] =
            &events[..]
        else {
            panic!("{events:?}");
        };
        assert_eq!(query, "rates");
        assert_eq!(sources[0].title, "Rates");
        assert_eq!(
            mock.requests()[0].json()["tools"],
            json!([{"google_search": {}}])
        );
    }
}
