//! The guarantees of the other tests, on bodies nobody thought of.
#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{json, Map, Value};
use support::*;

/// Names that the walk treats in a special way, and one it does not know.
const KEYS: [&str; 42] = [
    "type",
    "role",
    "content",
    "text",
    "input",
    "name",
    "id",
    "tool_use_id",
    "call_id",
    "arguments",
    "output",
    "system",
    "messages",
    "tools",
    "metadata",
    "user_id",
    "user",
    "thinking",
    "citations",
    "source",
    "data",
    "title",
    "input_schema",
    "parameters",
    "properties",
    "required",
    "enum",
    "default",
    "description",
    "model",
    "cache_control",
    "client_metadata",
    "max_tokens",
    "signature",
    "encrypted_content",
    "action",
    "env",
    "command",
    "tool_choice",
    "stop",
    "namespace",
    "future_field",
];

const WORDS: [&str; 14] = [
    "user",
    "assistant",
    "text",
    "tool_use",
    "tool_result",
    "document",
    "thinking",
    "function_call",
    "message",
    "object",
    "search_result",
    "custom_tool_call",
    "reasoning",
    "some words here",
];

/// Secrets always come with spaces: alone, one can look like the name of a
/// tool, which stays intact. The oracle covers secrets alone.
fn string() -> impl Strategy<Value = String> {
    let secret = (0..secrets().len(), "[ -~]{0,6}", "[ -~é\\n]{0,6}").prop_map(|(i, a, b)| {
        let secret = &secrets()[i].1;
        format!("{a} {secret} {b}")
    });
    prop_oneof![
        3 => select(&WORDS[..]).prop_map(str::to_owned),
        1 => "\\PC{0,12}",
        3 => secret,
        // JSON in a string.
        1 => (0..secrets().len()).prop_map(|i| json!({"a": [secrets()[i].1]}).to_string()),
    ]
}

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        6 => string().prop_map(Value::from),
        1 => any::<bool>().prop_map(Value::from),
        1 => any::<i64>().prop_map(Value::from),
        1 => any::<f64>().prop_map(Value::from),
        1 => Just(Value::Null),
        1 => Just(33_612_345_678_u64.into()),
    ];
    leaf.prop_recursive(5, 60, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::from),
            prop::collection::vec((key(), inner), 0..6)
                .prop_map(|members| Value::Object(members.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

fn key() -> impl Strategy<Value = String> {
    prop_oneof![
        9 => select(&KEYS[..]).prop_map(str::to_owned),
        1 => string(),
    ]
}

/// Text can itself be JSON, where the engine meets the escaped form of a value.
fn written_in_files() -> Vec<(&'static str, String)> {
    let escaped = secrets().into_iter().map(|(entity, value)| {
        let quoted = Value::from(value).to_string();
        (entity, quoted[1..quoted.len() - 1].to_owned())
    });
    secrets().into_iter().chain(escaped).collect()
}

#[test]
fn any_body_leaves_clean_and_comes_back_exact() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    // The provider repeats what it got, where the client sees it.
    let options = Options {
        engine: Arc::new(KnownValues(written_in_files())),
        ..Options::default()
    };
    let setup = runtime.block_on(gateway(options, |received| {
        json_reply(&json!({"type": "message", "content": [
            {"type": "text", "text": String::from_utf8_lossy(&received.body)}]}))
    }));
    let blocked = std::cell::Cell::new(0);
    let cases = 300;
    let mut runner = TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    });
    let body = prop::collection::vec((key(), json_value()), 1..6)
        .prop_map(|members| Value::Object(members.into_iter().collect::<Map<_, _>>()));
    let result = runner.run(&body, |body| {
        let path = "/anthropic/v1/messages";
        let before = setup.count();
        let (status, reply) = runtime.block_on(setup.post(path, &body));
        if !status.is_success() {
            blocked.set(blocked.get() + 1);
            prop_assert_eq!(setup.count(), before);
            assert_clean(&reply, "refusal");
            return Ok(());
        }
        let sent = setup.last();
        assert_clean(&sent.everything(), &body.to_string());
        // Still the same document, apart from the masked strings.
        prop_assert_eq!(shape(&sent.json()), shape(&body));
        Ok(())
    });
    result.unwrap();
    println!("{} blocked of {cases}", blocked.get());
    assert!(blocked.get() < cases / 2);
}

/// The structure of a document, without its strings and numbers.
fn shape(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            // Masked keys are sorted differently by this parser.
            let mut shapes: Vec<_> = members.values().map(shape).collect();
            shapes.sort_by_key(Value::to_string);
            Value::from(shapes)
        }
        Value::Array(items) => items.iter().map(shape).collect(),
        Value::String(_) | Value::Number(_) => Value::from("leaf"),
        other => other.clone(),
    }
}
