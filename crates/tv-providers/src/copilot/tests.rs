use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::testing::{client, collect, conversation, private_key, Canned, Mock};

/// A runtime that answers every call and plays `events` after `session.send`.
struct Runtime {
    address: String,
    calls: Arc<Mutex<Vec<Value>>>,
}

fn event(kind: &str, data: Value) -> Value {
    json!({"type": kind, "data": data})
}

fn delta(id: &str, text: &str) -> Value {
    event(
        "assistant.message_delta",
        json!({"messageId": id, "deltaContent": text}),
    )
}

impl Runtime {
    async fn start(failing: &'static str, error: Value, events: Vec<Value>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&calls);
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = Vec::new();
                while socket.read_buf(&mut buffer).await.unwrap_or(0) > 0 {
                    while let Some(call) = take_message(&mut buffer) {
                        log.lock().unwrap().push(call.clone());
                        let Some(method) = call["method"].as_str() else {
                            continue;
                        };
                        let mut reply = json!({"jsonrpc": "2.0", "id": call["id"]});
                        if method == failing {
                            reply["error"] = error.clone();
                        } else {
                            reply["result"] = match method {
                                "connect" => json!({"ok": true, "protocolVersion": 4}),
                                "models.list" => json!({"models": [
                                    {"id": "a", "name": "Model A", "policy": {"state": "enabled"}},
                                    {"id": "b", "name": "Model B", "policy": {"state": "disabled"}},
                                    {"id": "c", "name": "Model C"},
                                ]}),
                                _ => json!({}),
                            };
                        }
                        send(&mut socket, &reply).await;
                        if method == "session.send" {
                            // An unsupported question must be answered.
                            let ask = json!({"jsonrpc": "2.0", "id": 900, "method": "ask"});
                            send(&mut socket, &ask).await;
                            for event in &events {
                                let params = json!({"sessionId": call["params"]["sessionId"],
                                                    "event": event});
                                let event = json!({"jsonrpc": "2.0", "method": "session.event",
                                                   "params": params});
                                send(&mut socket, &event).await;
                            }
                        }
                    }
                }
            }
        });
        Self { address, calls }
    }

    async fn working(events: Vec<Value>) -> Self {
        Self::start("", Value::Null, events).await
    }

    fn methods(&self) -> Vec<String> {
        let calls = self.calls.lock().unwrap();
        let methods = calls.iter().filter_map(|c| c["method"].as_str());
        methods.map(str::to_owned).collect()
    }

    async fn saw(&self, method: &str) {
        for _ in 0..500 {
            if self.methods().iter().any(|m| m == method) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{method} never came: {:?}", self.methods());
    }
}

async fn send(socket: &mut tokio::net::TcpStream, message: &Value) {
    let body = message.to_string();
    let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = socket.write_all(frame.as_bytes()).await;
}

fn take_message(buffer: &mut Vec<u8>) -> Option<Value> {
    let head = buffer.windows(4).position(|w| w == b"\r\n\r\n")?;
    let line = std::str::from_utf8(&buffer[..head]).unwrap();
    let length: usize = line.strip_prefix("Content-Length: ")?.parse().unwrap();
    let body = head + 4;
    (buffer.len() >= body + length).then(|| {
        let message = serde_json::from_slice(&buffer[body..body + length]).unwrap();
        buffer.drain(..body + length);
        message
    })
}

async fn github() -> Mock {
    let reply = json!({"token": "installation-token", "expires_at": "2026-12-18T13:00:00Z"});
    let reply = Canned::json(201, &reply.to_string());
    Mock::start(vec![reply.clone(), reply]).await
}

fn copilot(runtime: &Runtime, github: &Mock) -> Copilot {
    let app = App {
        id: "Iv1.app".into(),
        installation: "42".into(),
        private_key: private_key(false),
    };
    let token = Some(Secret::new("shared word"));
    let mut copilot = Copilot::new(client(), &runtime.address, token, app).unwrap();
    copilot.github = github.url.clone();
    copilot
}

#[tokio::test]
async fn a_chat_uses_the_organisation_token_and_leaves_nothing_behind() {
    let usage = |finish: &str| {
        event(
            "assistant.usage",
            json!({"inputTokens": 30, "outputTokens": 5, "cacheReadTokens": 20,
                   "finishReason": finish}),
        )
    };
    let mut other_agent = delta("z", "ignored");
    other_agent["agentId"] = json!("sub");
    let runtime = Runtime::working(vec![
        event("assistant.turn_start", json!({})),
        other_agent,
        delta("m", "Hello "),
        delta("m", "PERSON_1"),
        event(
            "assistant.message",
            json!({"messageId": "m", "content": "Hello PERSON_1"}),
        ),
        usage("length"),
        event("session.idle", json!({})),
        delta("m", "never shown"),
    ])
    .await;
    let github = github().await;
    let copilot = copilot(&runtime, &github);

    let (text, end) = collect(copilot.stream_chat(conversation("a")).await).await;
    assert_eq!(text, "Hello PERSON_1");
    let usage = Some(Usage {
        input: 30,
        output: 5,
        cached: 20,
    });
    let reason = FinishReason::Length;
    assert_eq!(end, Ok(ChatEvent::Done { reason, usage }));

    runtime.saw("session.delete").await;
    assert_eq!(
        runtime.methods(),
        [
            "connect",
            "session.create",
            "session.options.update",
            "session.send",
            "session.delete"
        ]
    );
    let calls = runtime.calls.lock().unwrap().clone();
    assert_eq!(calls[0]["params"]["token"], "shared word");
    let create = &calls[1]["params"];
    assert_eq!(create["model"], "a");
    assert_eq!(create["github"]["token"], "installation-token");
    assert_eq!(create["github"]["telemetryEnabled"], false);
    assert_eq!(create["tools"]["availableTools"], json!([]));
    assert_eq!(
        create["systemMessage"],
        json!({"mode": "replace", "content": "Be brief"})
    );
    let prompt = calls[3]["params"]["prompt"].as_str().unwrap();
    assert!(prompt.contains("{\"role\":\"user\",\"text\":\"Hello PERSON_1\"}\n"));
    assert!(prompt.contains("{\"role\":\"assistant\",\"text\":\"Hi\"}\n"));
    assert!(prompt.ends_with("\n\nBye"));
    let refusal = calls.iter().find(|c| c["id"] == 900).unwrap();
    assert_eq!(refusal["error"]["code"], -32601);

    let sign_in = &github.requests()[0];
    assert_eq!(sign_in.line, "POST /app/installations/42/access_tokens");
    assert_eq!(
        sign_in.json(),
        json!({"permissions": {"organization_copilot_requests": "read"}})
    );
    assert_eq!(sign_in.header("authorization").split('.').count(), 3);
}

#[tokio::test]
async fn a_reply_that_does_not_stream_is_shown_once() {
    let runtime = Runtime::working(vec![
        event(
            "assistant.message",
            json!({"messageId": "m", "content": "All at once"}),
        ),
        event("session.idle", json!({})),
    ])
    .await;
    let github = github().await;
    let copilot = copilot(&runtime, &github);
    let reply = copilot.stream_chat(conversation("a"));
    let (text, end) = collect(reply.await).await;
    assert_eq!(text, "All at once");
    let reason = FinishReason::Complete;
    let usage = None;
    assert_eq!(end, Ok(ChatEvent::Done { reason, usage }));
}

#[tokio::test]
async fn leaving_stops_the_reply_and_deletes_the_session() {
    let runtime = Runtime::working(vec![delta("m", "Once upon")]).await;
    let github = github().await;
    let mut stream = copilot(&runtime, &github)
        .stream_chat(conversation("a"))
        .await
        .unwrap();
    let first = stream.next().await.unwrap();
    assert_eq!(first, Ok(ChatEvent::Text("Once upon".into())));
    drop(stream);
    runtime.saw("session.delete").await;
    assert!(runtime.methods().contains(&"session.abort".to_owned()));
}

#[tokio::test]
async fn failures_are_typed_and_the_session_is_deleted() {
    let failed = |kind: &str, code: &str| {
        let data = json!({"errorType": kind, "errorCode": code, "message": "no"});
        event("session.error", data)
    };
    for (events, expected) in [
        (
            vec![failed("authentication", "no_account")],
            ProviderError::InvalidCredentials,
        ),
        (
            vec![delta("m", "x"), failed("rate_limit", "rate_limited")],
            ProviderError::RateLimited { retry_after: None },
        ),
        (
            vec![delta("m", "x"), delta("n", "started over")],
            ProviderError::Interrupted,
        ),
        (
            vec![event("session.idle", json!({"aborted": true}))],
            ProviderError::Interrupted,
        ),
        (vec![delta("m", "silence")], ProviderError::Timeout),
    ] {
        let runtime = Runtime::working(events).await;
        let github = github().await;
        let copilot = copilot(&runtime, &github);
        let reply = copilot.stream_chat(conversation("a"));
        let (_, end) = collect(reply.await).await;
        assert_eq!(end, Err(expected));
        runtime.saw("session.delete").await;
    }
}

#[tokio::test]
async fn refused_calls_never_quote_the_token() {
    let message = "bad token installation-token for this model";
    let error = json!({"code": -32000, "message": message});
    let runtime = Runtime::start("session.create", error, vec![]).await;
    let github = github().await;
    let copilot = copilot(&runtime, &github);
    let reply = copilot.stream_chat(conversation("a"));
    let (_, end) = collect(reply.await).await;
    let error = end.unwrap_err();
    assert!(matches!(error, ProviderError::Rejected { .. }), "{error:?}");
    assert!(!format!("{error:?}").contains("installation-token"));
}

#[tokio::test]
async fn models_disabled_by_the_organisation_are_left_out() {
    let runtime = Runtime::working(vec![]).await;
    let github = github().await;
    let copilot = copilot(&runtime, &github);
    copilot.verify().await.unwrap();
    let models = copilot.list_models().await.unwrap();
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    // The second call reused the installation token.
    assert_eq!(github.requests().len(), 1);
}

#[tokio::test]
async fn a_missing_permission_is_explained() {
    for (status, expected) in [
        (401, ProviderError::InvalidCredentials),
        (422, ProviderError::PermissionDenied),
        (
            404,
            ProviderError::InvalidAccount("the GitHub App has no such installation"),
        ),
    ] {
        let runtime = Runtime::working(vec![]).await;
        let github = Mock::start(vec![Canned::json(status, r#"{"message": "no"}"#)]).await;
        assert_eq!(copilot(&runtime, &github).verify().await, Err(expected));
        assert!(runtime.methods().is_empty());
    }
}

#[tokio::test]
async fn another_protocol_version_is_refused() {
    let error = json!({"code": -32601, "message": "unknown method"});
    let runtime = Runtime::start("connect", error, vec![]).await;
    let github = github().await;
    assert!(copilot(&runtime, &github).verify().await.is_err());
}
