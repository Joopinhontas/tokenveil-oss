//! Time added by the gateway, detection excluded: the engine of this test only
//! looks for `@`. Run it with
//! `cargo test --release -p tv-gateway --test latency -- --ignored --nocapture`.
#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use support::*;
use tv_core::{DetectOptions, Engine, EngineError, EntityType, Span};

struct Addresses;

impl Engine for Addresses {
    fn version(&self) -> &str {
        "addresses"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let word = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
        text.match_indices('@')
            .map(|(at, _)| {
                let start = text[..at].rfind(|c| !word(c)).map_or(0, |i| i + 1);
                let after = &text[at + 1..];
                let end = at + 1 + after.find(|c| !word(c)).unwrap_or(after.len());
                Ok(Span {
                    start,
                    end,
                    entity: EntityType::new("EMAIL")?,
                    score: 1.0,
                })
            })
            .collect()
    }
}

/// A coding session: a tool call and its output, again and again.
fn turn(number: usize, values: usize) -> [Value; 2] {
    let mut output = String::new();
    for line in 0..45 {
        let value = (number * 45 + line) % values;
        output += &format!("{line:>4}  let owner_{line} = \"user{value}@example.com\";\n");
    }
    let id = format!("toolu_{number}");
    [
        json!({"role": "assistant", "content": [
            {"type": "text", "text": format!("Reading part {number}.")},
            {"type": "tool_use", "id": id, "name": "Read", "input": {"file_path": format!("/src/part{number}.rs")}}]}),
        json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": id, "content": output}]}),
    ]
}

fn history(turns: usize, values: usize) -> String {
    let mut messages = vec![json!({"role": "user", "content": "Review the project."})];
    messages.extend((0..turns).flat_map(|number| turn(number, values)));
    json!({"model": "claude-opus-5-5", "max_tokens": 9, "messages": messages}).to_string()
}

async fn time(setup: &Setup, body: &str) -> Duration {
    let start = Instant::now();
    let (status, _) = setup
        .post_raw("/anthropic/v1/messages", body.to_owned())
        .await;
    assert!(status.is_success());
    start.elapsed()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "a measure, not a check"]
async fn added_latency() {
    let turns = 180;
    for values in [50, 2000, 8000] {
        let respond = |_: &Received| json_reply(&json!({"type": "message"}));
        let options = Options {
            engine: Arc::new(Addresses),
            ..Options::default()
        };
        let setup = gateway(options, respond).await;
        let (direct, _) = provider(respond).await;
        let mut plain = Vec::new();
        let mut warm = Vec::new();
        let first = history(turns, values);
        let cold = time(&setup, &first).await;
        for extra in 1..=20 {
            let body = history(turns + extra, values);
            let start = Instant::now();
            let request = setup.client.post(&direct).body(body.clone());
            request.send().await.unwrap().bytes().await.unwrap();
            plain.push(start.elapsed());
            warm.push(time(&setup, &body).await);
        }
        plain.sort();
        warm.sort();
        println!(
            "{} KB, up to {values} values: direct {:?}, cold {cold:?}, warm median {:?}, worst {:?}",
            first.len() / 1000,
            plain[10],
            warm[10],
            warm[19]
        );
    }
}
