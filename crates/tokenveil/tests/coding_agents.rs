//! The gateway with the real engine: names that coding agents really use must
//! not block their requests, and a secret hidden in a name must.
//!
//!     TOKENVEIL_MODELS_DIR=<models> cargo test -p tokenveil --test coding_agents -- --ignored
//!
//! `coding_agents.json` holds the names, protocol fields and headers recorded
//! from Claude Code 2.1.351 and Codex 0.142.0, and those of common MCP servers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::{Json, Router};
use serde_json::{json, Value};
use tv_core::{Activity, ActivityLog, MemoryStore, StoreError};
use tv_engine::{DefaultEngine, EngineConfig};
use tv_gateway::{router, GatewayConfig, GatewayState, Provider};

struct NoLog;

impl ActivityLog for NoLog {
    fn record(&self, _: Activity) -> Result<(), StoreError> {
        Ok(())
    }
}

async fn listen(app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    address
}

fn recorded() -> Value {
    serde_json::from_str(include_str!("coding_agents.json")).unwrap()
}

fn texts(list: &Value) -> Vec<&str> {
    let list = list.as_array().unwrap();
    list.iter().map(|text| text.as_str().unwrap()).collect()
}

fn pairs(list: &Value) -> Vec<(&str, &str)> {
    let list = list.as_array().unwrap();
    list.iter()
        .map(|pair| (pair[0].as_str().unwrap(), pair[1].as_str().unwrap()))
        .collect()
}

/// A request with every recorded name at once.
fn ordinary() -> Value {
    let recorded = recorded();
    let properties: serde_json::Map<String, Value> = texts(&recorded["properties"])
        .into_iter()
        .map(|name| (name.to_owned(), json!({"type": "string"})))
        .collect();
    let tools: Vec<Value> = texts(&recorded["names"])
        .into_iter()
        .map(|name| {
            json!({"name": name, "input_schema": {"type": "object", "properties": properties}})
        })
        .collect();
    let fields: Vec<Value> = pairs(&recorded["fields"])
        .into_iter()
        .map(|(field, value)| json!({ field: value }))
        .collect();
    json!({"model": "claude-opus-5-5", "max_tokens": 9, "tools": tools, "context_management": fields,
           "messages": [{"role": "user", "content": "Use Google Drive and the postgres server."}]})
}

#[tokio::test]
#[ignore = "needs the models"]
async fn ordinary_names_pass_and_secrets_in_names_do_not() {
    let models = std::env::var("TOKENVEIL_MODELS_DIR").expect("TOKENVEIL_MODELS_DIR");
    let received = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&received);
    let provider = listen(Router::new().fallback(move || {
        count.fetch_add(1, Ordering::Relaxed);
        async { Json(json!({})) }
    }))
    .await;
    let mut config = GatewayConfig::default();
    let upstream = format!("http://{provider}");
    config.upstreams = config
        .upstreams
        .with(Provider::Anthropic, &upstream)
        .unwrap();
    let engine = DefaultEngine::load(&EngineConfig::new(models)).unwrap();
    let state = GatewayState::new(
        Arc::new(engine),
        Arc::new(MemoryStore::default()),
        Arc::new(NoLog),
        config,
    )
    .unwrap();
    let gateway = listen(router(state)).await;
    let client = reqwest::Client::new();
    let send = |body: Value, header: Option<(&'static str, String)>| {
        let mut request = client
            .post(format!("http://{gateway}/anthropic/v1/messages"))
            .body(body.to_string());
        for (name, value) in pairs(&recorded()["headers"]) {
            request = request.header(name, value);
        }
        if let Some((name, value)) = header {
            request = request.header(name, value);
        }
        async move {
            let response = request.send().await.unwrap();
            (response.status().as_u16(), response.text().await.unwrap())
        }
    };

    let (status, reply) = send(ordinary(), None).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(received.load(Ordering::Relaxed), 1);

    // Made here: the repository holds nothing that looks like a secret.
    let random = |length: u64| -> String {
        (1..=length)
            .map(|n| char::from_digit((n * n * 7919 % 36) as u32, 36).unwrap())
            .map(|c| if c < 'h' { c.to_ascii_uppercase() } else { c })
            .collect()
    };
    let token = format!("ghp_{}", random(36));
    let key = format!("sk-ant-api03-{}", random(24));
    let mut in_tool = ordinary();
    in_tool["tools"][0]["name"] = json!(token);
    let mut in_property = ordinary();
    in_property["tools"][0]["input_schema"]["properties"][&key] = json!({});
    let mut in_key = ordinary();
    in_key["future"] = json!({ "mode": {"name": token} });
    let path = "/home/jean.dupont/project".to_owned();
    let cases = [
        (in_tool, None),
        (in_property, None),
        (in_key, None),
        (ordinary(), Some(("x-claude-code-workspace", path))),
    ];
    for (body, header) in cases {
        let (status, reply) = send(body, header).await;
        assert_eq!(status, 400, "{reply}");
        assert!(reply.contains("cannot be masked there"), "{reply}");
        for secret in [&token, &key, "jean.dupont"] {
            assert!(!reply.contains(secret), "{reply}");
        }
    }
    assert_eq!(received.load(Ordering::Relaxed), 1);
}
