//! Whatever goes wrong, nothing leaves unmasked and the client is told why.
#![allow(clippy::unwrap_used)]

mod support;

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use support::*;
use tv_core::{
    Activity, ActivityLog, Admission, AdmissionLimits, DetectOptions, Engine, EngineError,
    EntityType, MemoryStore, Outcome, Session, SessionError, SessionStore, Span, StoreError,
};
use tv_gateway::Provider;

const MESSAGES: &str = "/anthropic/v1/messages";
const RESPONSES: &str = "/openai/v1/responses";

fn ok(_: &Received) -> Response {
    json_reply(&json!({"ok": true}))
}

fn ask(text: &str) -> Value {
    json!({"model": "claude-opus-5-5", "max_tokens": 9, "messages": [{"role": "user", "content": text}]})
}

/// Checks that the request was refused before anything left.
async fn assert_blocked(setup: &Setup, path: &str, body: impl Into<reqwest::Body>, reason: &str) {
    let (status, reply) = setup.post_raw(path, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
    let reply: Value = serde_json::from_str(&reply).unwrap();
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("TokenVeil: ") && message.contains(reason),
        "{message}"
    );
    assert_clean(message, reason);
    assert_eq!(reply["type"] == "error", path.starts_with("/anthropic"));
    assert_eq!(setup.count(), 0);
    let outcomes = setup.outcomes();
    // The log keeps a name that the page translates, never a sentence.
    let coded = |outcome: &Outcome| match outcome {
        Outcome::Blocked { reason } => reason.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
        _ => false,
    };
    assert!(outcomes.iter().all(coded), "{outcomes:?}");
}

struct Broken {
    panics: bool,
}

impl Engine for Broken {
    fn version(&self) -> &str {
        "broken"
    }

    fn detect(&self, _: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        assert!(!self.panics, "the model crashed");
        Err(EngineError::Detection("no memory".into()))
    }
}

/// Ranges that match nothing in the text.
struct Wrong(usize, usize);

impl Engine for Wrong {
    fn version(&self) -> &str {
        "wrong"
    }

    fn detect(&self, _: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        Ok(vec![Span {
            start: self.0,
            end: self.1,
            entity: EntityType::new("PERSON")?,
            score: 1.0,
        }])
    }
}

struct BrokenStore {
    reads: bool,
}

impl SessionStore for BrokenStore {
    fn update(
        &self,
        _: &str,
        change: &mut dyn FnMut(&mut Session) -> Result<(), SessionError>,
    ) -> Result<(), StoreError> {
        change(&mut Session::default())?;
        Err(StoreError::Unavailable("disk full".into()))
    }

    fn snapshot(&self, _: &str) -> Result<Option<Session>, StoreError> {
        if self.reads {
            Ok(None)
        } else {
            Err(StoreError::Unavailable("locked".into()))
        }
    }
}

struct BrokenLog;

impl ActivityLog for BrokenLog {
    fn record(&self, _: Activity) -> Result<(), StoreError> {
        Err(StoreError::Unavailable("disk full".into()))
    }
}

#[tokio::test]
async fn a_failing_part_blocks_everything() {
    let engine = |engine| Options {
        engine,
        ..Options::default()
    };
    let store = |reads| Options {
        store: Arc::new(BrokenStore { reads }),
        ..Options::default()
    };
    let cases = [
        (
            engine(Arc::new(Broken { panics: false })),
            "detection failed",
        ),
        (engine(Arc::new(Broken { panics: true })), "analysis failed"),
        (engine(Arc::new(Wrong(0, 9999))), "blocked"),
        (engine(Arc::new(Wrong(3, 1))), "blocked"),
        // In the middle of a character.
        (engine(Arc::new(Wrong(0, 3))), "blocked"),
        (store(true), "session storage failed"),
        (store(false), "session storage failed"),
        (
            Options {
                activity: Some(Arc::new(BrokenLog)),
                ..Options::default()
            },
            "the activity log is unavailable",
        ),
        (
            Options {
                change: Box::new(|state| {
                    state.with_options(|| Err(StoreError::Unavailable("locked".into())))
                }),
                ..Options::default()
            },
            "settings cannot be read",
        ),
    ];
    for (options, reason) in cases {
        let setup = gateway(options, ok).await;
        let text = &secrets()[0].1;
        assert_blocked(&setup, MESSAGES, ask(text).to_string(), reason).await;
        let body = json!({"model": "gpt-5.5", "input": text}).to_string();
        assert_blocked(&setup, RESPONSES, body, reason).await;
    }
}

#[tokio::test]
async fn unreadable_requests_are_blocked() {
    let setup = gateway(Options::default(), ok).await;
    let secret = &secrets()[1].1;
    let duplicate = format!(r#"{{"model": "m", "input": "a", "input": "{secret}"}}"#);
    let deep = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
    let bodies: [Vec<u8>; 8] = [
        Vec::new(),
        format!("{{\"input\": \"{secret}").into(),
        format!("{{\"input\": \"{secret}\"}} trailing").into(),
        duplicate.into(),
        b"{\"input\": \"\xff\xfe\"}".to_vec(),
        format!("{{\"input\": {deep}}}").into(),
        format!("[\"{secret}\"]").into(),
        format!("\"{secret}\"").into(),
    ];
    for body in bodies {
        assert_blocked(&setup, RESPONSES, body, "blocked").await;
    }
}

#[tokio::test]
async fn compressed_requests_are_read_within_the_limit() {
    let mut options = Options::default();
    options.config.max_body_bytes = 100_000;
    let setup = gateway(options, ok).await;
    let gzip = |data: &str| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(data.as_bytes()).unwrap();
        encoder.finish().unwrap()
    };
    let zstd = |data: &str| zstd::encode_all(data.as_bytes(), 3).unwrap();
    let send = |encoding: &'static str, body: Vec<u8>| {
        let request = setup.client.post(format!("{}{RESPONSES}", setup.url));
        async move {
            let request = request.header("content-encoding", encoding).body(body);
            let response = request.send().await.unwrap();
            (response.status(), response.text().await.unwrap())
        }
    };
    let body = json!({"model": "gpt-5.5", "input": secrets()[0].1}).to_string();
    for (encoding, data) in [("gzip", gzip(&body)), ("zstd", zstd(&body))] {
        let (status, _) = send(encoding, data).await;
        assert_eq!(status, StatusCode::OK);
        let got = setup.last();
        assert_eq!(got.json()["input"], "<PERSON_1>");
        assert!(!got.headers.contains_key("content-encoding"));
    }
    let sent = setup.count();
    let large = json!({"model": "gpt-5.5", "input": "a".repeat(200_000)}).to_string();
    for (encoding, data) in [
        ("identity", large.clone().into_bytes()),
        ("gzip", gzip(&large)),
        ("zstd", zstd(&large)),
        ("br", body.clone().into_bytes()),
        ("gzip, zstd", gzip(&body)),
        // Declared compression that is not there.
        ("gzip", body.into_bytes()),
    ] {
        let (status, reply) = send(encoding, data).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{encoding} {reply}");
    }
    assert_eq!(setup.count(), sent);
}

fn with_block(block: &Value) -> String {
    json!({"model": "claude-opus-5-5", "messages": [{"role": "user", "content": [block]}]})
        .to_string()
}

#[tokio::test]
async fn content_that_cannot_be_read_is_blocked() {
    let data = "iVBORw0KGgo=";
    let base64 = |kind| json!({"type": "base64", "media_type": kind, "data": data});
    let image = json!({"type": "image", "source": base64("image/png")});
    let blocks = [
        image.clone(),
        json!({"type": "document", "source": base64("application/pdf")}),
        json!({"type": "document", "source": {"type": "url", "url": "https://host/a.pdf"}}),
        json!({"type": "document", "source": {"type": "file", "file_id": "file_1"}}),
        json!({"type": "tool_result", "tool_use_id": "toolu_1", "content": [image]}),
        json!({"type": "container_upload", "file_id": "file_1"}),
        json!({"type": "input_image", "image_url": format!("data:image/png;base64,{data}")}),
        json!({"type": "input_audio", "input_audio": {"data": data, "format": "wav"}}),
        json!({"type": "input_file", "file_data": data}),
        json!({"type": "a_future_media", "image_url": {"url": "https://host/a.png"}}),
    ];
    let setup = gateway(Options::default(), ok).await;
    for block in &blocks {
        assert_blocked(&setup, MESSAGES, with_block(block), "cannot be checked").await;
        let body = json!({"model": "gpt-5.5", "input": [{"role": "user", "content": [block]}]});
        assert_blocked(&setup, RESPONSES, body.to_string(), "cannot be checked").await;
    }

    let mut options = Options::default();
    options.config.allow_media = true;
    let setup = gateway(options, ok).await;
    for block in &blocks {
        let (status, _) = setup.post_raw(MESSAGES, with_block(block)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(setup.last().body, with_block(block).as_bytes());
    }
    // The text around it is still analysed.
    let mut titled = blocks[1].clone();
    titled["title"] = secrets()[0].1.clone().into();
    setup.post_raw(MESSAGES, with_block(&titled)).await;
    assert_clean(&setup.last().everything(), "title");
}

/// `allow_media` lets binary content through, not what surrounds it.
#[tokio::test]
async fn allowed_media_do_not_carry_text() {
    let mut options = Options::default();
    options.config.allow_media = true;
    let setup = gateway(options, ok).await;
    let secret = secrets()[0].1.clone();
    let png = "iVBORw0KGgo=";
    for block in [
        json!({"type": "image", "source": {"type": "text", "data": secret}}),
        json!({"type": "image", "source": {"type": "base64", "data": secret}}),
        json!({"type": "image", "source": {"type": "base64", "data": png, "note": secret}}),
        json!({"type": "image", "source": {"type": "content", "content": [{"type": "text", "text": secret}]}}),
        json!({"type": "document", "source": {"type": "url", "url": format!("https://host/{secret}.pdf")}}),
        json!({"type": "document", "source": {"type": "file", "file_id": secret}}),
        json!({"type": "input_image", "image_url": format!("data:image/png;name={secret};base64,{png}")}),
        json!({"type": "file", "file": {"filename": secret, "file_data": png}}),
        json!({"type": "input_audio", "input_audio": {"data": png, "transcript": secret}}),
    ] {
        let (status, reply) = setup.post_raw(MESSAGES, with_block(&block)).await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        assert_clean(&setup.last().everything(), &block.to_string());
    }
}

/// A short number stays a number, unless its field names a code.
#[tokio::test]
async fn short_numbers_are_masked_only_where_they_are_codes() {
    let options = Options {
        engine: Arc::new(KnownValues(vec![("PASSWORD", "4821".into())])),
        ..Options::default()
    };
    let setup = gateway(options, ok).await;
    let input = json!({"limit": 4821, "offset": 12, "port": 4821, "pin_count": 4821,
                       "pin": 4821, "card": {"cardPin": 4821}});
    let block = json!({"type": "tool_use", "id": "toolu_1", "name": "t", "input": input});
    setup.post_raw(MESSAGES, with_block(&block)).await;
    assert_eq!(
        setup.last().json()["messages"][0]["content"][0]["input"],
        json!({"limit": 4821, "offset": 12, "port": 4821, "pin_count": 4821,
               "pin": "<PASSWORD_1>", "card": {"cardPin": "<PASSWORD_1>"}})
    );
}

#[tokio::test]
async fn data_nested_too_deeply_is_refused() {
    let setup = gateway(Options::default(), ok).await;
    let closed = gateway(Options::default(), ok).await;
    let nested = |depth: usize| format!("{}1{}", "[".repeat(depth), "]".repeat(depth));
    // The body itself opens two: the object and the list of items.
    let call = |arguments: &str| {
        json!({"model": "gpt-5.5", "input": [{"type": "function_call", "call_id": "call_1",
            "name": "t", "arguments": arguments}]})
        .to_string()
    };
    let field = |depth| format!("{{\"future\": {}}}", nested(depth));
    for body in [field(99), call(&nested(100))] {
        let (status, reply) = setup.post_raw(RESPONSES, body).await;
        assert_eq!(status, StatusCode::OK, "{reply}");
    }
    assert_blocked(&closed, RESPONSES, field(100), "nested too deeply").await;
    assert_blocked(&closed, RESPONSES, call(&nested(101)), "nested too deeply").await;
    // JSON in a string, in a string, and so on.
    let strings =
        |count| (0..count).fold(json!({"a": 1}), |inner, _| json!({"a": inner.to_string()}));
    let metadata = |count| json!({"client_metadata": strings(count)}).to_string();
    let (status, _) = setup.post_raw(RESPONSES, metadata(4)).await;
    assert_eq!(status, StatusCode::OK);
    assert_blocked(&closed, RESPONSES, metadata(5), "nested too deeply").await;
}

#[tokio::test]
async fn encrypted_fields_cannot_smuggle_text() {
    let setup = gateway(Options::default(), ok).await;
    let secret = &secrets()[0].1;
    for blob in forms(&secret.repeat(20)) {
        for block in [
            json!({"type": "redacted_thinking", "data": blob}),
            json!({"type": "thinking", "thinking": "a", "signature": blob}),
            json!({"type": "web_search_result", "encrypted_content": blob}),
        ] {
            assert_blocked(&setup, MESSAGES, with_block(&block), "encrypted block").await;
        }
    }
}

#[tokio::test]
async fn unknown_routes_queries_and_headers_do_not_pass() {
    let setup = gateway(Options::default(), ok).await;
    let secret = secrets()[0].1.clone();
    for path in [
        "/anthropic/v1/files",
        "/anthropic/v1/messages/batches",
        "/anthropic/v1/messages/",
        "/anthropic/v1/../v1/messages/x",
        "/openai/v1/embeddings",
        "/openai/v1/images/generations",
        "/chatgpt/other",
        "/anthropic/v1/messages?note=hello",
        "/anthropic/v1/messages?beta=hello",
        "/openai/v1/responses?user=jdoe",
    ] {
        let (status, _) = setup.post(path, &ask(&secret)).await;
        assert!(status.is_client_error(), "{path}");
    }
    for path in ["/", "/v1/messages", "/other/v1/messages"] {
        let (status, reply) = setup.post(path, &ask(&secret)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(reply.contains("base URL"));
    }
    assert_eq!(setup.count(), 0);

    let request = |name: &str, value: &str| {
        setup
            .client
            .post(format!("{}{MESSAGES}", setup.url))
            .header(name, value)
            .body(ask("Hello").to_string())
            .send()
    };
    for name in [
        "cookie",
        "referer",
        "x-forwarded-for",
        "x-custom",
        "x-codex-turn-metadata",
        "traceparent",
        "from",
        "origin",
    ] {
        assert_eq!(
            request(name, "/home/jdoe").await.unwrap().status(),
            StatusCode::OK
        );
        let got = setup.last();
        assert!(!got.headers.contains_key(name), "{name}");
        assert!(!got.everything().contains("jdoe"));
    }
    request("anthropic-beta", "context-1m-2025-08-07,other-2025-01-01")
        .await
        .unwrap();
    assert!(setup.last().headers.contains_key("anthropic-beta"));
    let sent = setup.count();
    let reply = request("anthropic-beta", "context-1m-2025-08-07,jdoe@example.com")
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
    assert_eq!(setup.count(), sent, "only dated features are let through");
    let reply = request("anthropic-note", "my colleague jdoe@example.com")
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
    assert!(!reply.text().await.unwrap().contains("jdoe"));
    assert_eq!(setup.count(), sent);
}

#[tokio::test]
async fn connection_probes_of_the_clients() {
    let setup = gateway(Options::default(), ok).await;
    let send = |method, path: &str| {
        let url = format!("{}{path}", setup.url);
        setup.client.request(method, url)
    };
    let hello = send(Method::HEAD, "/anthropic/api/hello")
        .send()
        .await
        .unwrap();
    assert_eq!(hello.status(), StatusCode::OK);
    let upgrade = send(Method::GET, RESPONSES)
        .header("connection", "upgrade")
        .header("upgrade", "websocket")
        .send();
    assert_eq!(
        upgrade.await.unwrap().status(),
        StatusCode::UPGRADE_REQUIRED
    );
    assert_eq!(setup.count(), 0);
    for path in [
        "/anthropic/v1/models?limit=1000",
        "/openai/v1/models?client_version=0.142.0",
    ] {
        assert_eq!(
            send(Method::GET, path).send().await.unwrap().status(),
            StatusCode::OK
        );
    }
    assert_eq!(setup.last().uri, "/v1/models?client_version=0.142.0");
}

#[tokio::test]
async fn provider_errors_keep_what_the_client_needs_to_retry() {
    for status in [429, 529, 400, 500, 401] {
        let setup = gateway(Options::default(), move |received| {
            let text = received.json()["messages"][0]["content"].clone();
            let error =
                json!({"type": "error", "error": {"type": "overloaded_error", "message": text}});
            Response::builder()
                .status(status)
                .header("content-type", "application/json")
                .header("retry-after", "7")
                .header("x-should-retry", "true")
                .header("anthropic-ratelimit-unified-status", "rejected")
                .header("request-id", "req_01")
                .header("set-cookie", "a=b")
                .body(Body::from(error.to_string()))
                .unwrap()
        })
        .await;
        let text = &secrets()[0].1;
        let response = setup
            .client
            .post(format!("{}{MESSAGES}", setup.url))
            .body(ask(text).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), status);
        let headers = response.headers();
        assert_eq!(headers["retry-after"], "7");
        assert_eq!(headers["x-should-retry"], "true");
        assert_eq!(headers["anthropic-ratelimit-unified-status"], "rejected");
        assert_eq!(headers["request-id"], "req_01");
        assert!(!headers.contains_key("set-cookie"));
        let error: Value = response.json().await.unwrap();
        assert_eq!(error["error"]["message"], *text);
        assert_eq!(setup.count(), 1);
    }
}

#[tokio::test]
async fn unusable_replies_are_refused() {
    type Respond = fn(&Received) -> Response;
    let cases: [(Respond, &str); 2] = [
        (
            |_| {
                let reply = Response::builder().status(307);
                let reply = reply.header("location", "http://127.0.0.1:1/elsewhere");
                reply.body(Body::empty()).unwrap()
            },
            "redirect",
        ),
        (
            |_| {
                let reply = Response::builder().header("content-encoding", "br");
                reply.body(Body::from("xx")).unwrap()
            },
            "compressed",
        ),
    ];
    for (respond, reason) in cases {
        let setup = gateway(Options::default(), respond).await;
        let (status, reply) = setup.post(MESSAGES, &ask("Hello")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(reply.contains(reason));
        assert_eq!(setup.count(), 1);
    }
}

#[tokio::test]
async fn an_unreachable_provider_is_worth_a_retry() {
    // Bound and never listening: the port refuses connections, and no other
    // test can be given it in the meantime.
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let closed = reserved.local_addr().unwrap();
    let (url, _) = front(&format!("http://{closed}"), Options::default()).await;
    let request = reqwest::Client::new().post(format!("{url}{MESSAGES}"));
    let response = request.body(ask("Hello").to_string()).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(response.headers()["x-should-retry"], "true");
    assert!(response.text().await.unwrap().contains("cannot be reached"));
}

/// Finds every address, and takes its time.
struct Addresses;

impl Engine for Addresses {
    fn version(&self) -> &str {
        "addresses"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let Some(end) = text.find("@example.com").map(|at| at + 12) else {
            return Ok(Vec::new());
        };
        Ok(vec![Span {
            start: text[..end].rfind(' ').map_or(0, |at| at + 1),
            end,
            entity: EntityType::new("EMAIL")?,
            score: 1.0,
        }])
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn parallel_requests_of_a_conversation_agree_on_tokens() {
    let options = Options {
        engine: Arc::new(Addresses),
        store: Arc::new(MemoryStore::default()),
        ..Options::default()
    };
    let echo = |received: &Received| json_reply(&json!({"text": received.json()["input"]}));
    let setup = Arc::new(gateway(options, echo).await);
    let tasks: Vec<_> = (0..60)
        .map(|i| {
            let setup = Arc::clone(&setup);
            tokio::spawn(async move {
                let text = format!("write to user{}@example.com", i % 20);
                let body = json!({"model": "gpt-5.5", "input": text});
                let (_, reply) = setup.post(RESPONSES, &body).await;
                assert_eq!(serde_json::from_str::<Value>(&reply).unwrap()["text"], text);
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }
    let received = setup.received.lock().unwrap();
    let mut tokens: Vec<_> = received
        .iter()
        .map(|got| got.json()["input"].to_string())
        .collect();
    tokens.sort();
    tokens.dedup();
    assert_eq!(received.len(), 60);
    assert_eq!(tokens.len(), 20, "one token per value, one value per token");
}

#[tokio::test]
async fn only_official_hosts_are_accepted() {
    let config = tv_gateway::GatewayConfig::default();
    let upstreams = config.upstreams;
    assert!(upstreams
        .clone()
        .with(Provider::Anthropic, "https://evil.example")
        .is_err());
    assert!(upstreams
        .with(Provider::Anthropic, "http://api.anthropic.com")
        .is_err());
}

/// Holds every long text until it is let go.
#[derive(Default)]
struct Held {
    entered: AtomicBool,
    released: AtomicBool,
}

impl Engine for Held {
    fn version(&self) -> &str {
        "held"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        if text.len() >= 1_000 {
            self.entered.store(true, Ordering::SeqCst);
            while !self.released.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(Vec::new())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn large_analyses_beyond_the_limit_are_refused_and_nothing_leaves() {
    let engine = Arc::new(Held::default());
    let admission = Arc::new(Admission::new(AdmissionLimits {
        heavy_bytes: 1_000,
        permits: 1,
        queue: 0,
        wait: Duration::from_secs(5),
    }));
    let options = Options {
        engine: Arc::clone(&engine) as Arc<dyn Engine>,
        change: Box::new(move |state| state.with_admission(admission)),
        ..Options::default()
    };
    let setup = Arc::new(gateway(options, ok).await);
    let first = {
        let setup = Arc::clone(&setup);
        tokio::spawn(async move { setup.post(MESSAGES, &ask(&"a".repeat(2_000))).await })
    };
    while !engine.entered.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // A second large one finds every place taken.
    let response = setup
        .client
        .post(format!("{}{MESSAGES}", setup.url))
        .header("content-type", "application/json")
        .body(ask(&"b".repeat(2_000)).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "30");
    assert_eq!(response.headers()["x-should-retry"], "true");
    let reply: Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("busy") && !message.contains("bbbb"),
        "{message}"
    );
    assert_eq!(setup.count(), 0, "nothing left while the first one waits");
    assert!(setup.outcomes().contains(&Outcome::Blocked {
        reason: "server_busy".into()
    }));

    // A short message does not wait for the large ones.
    let (status, _) = setup.post(MESSAGES, &ask("Hello")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(setup.count(), 1);

    engine.released.store(true, Ordering::SeqCst);
    let (status, _) = first.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(setup.count(), 2);
}
