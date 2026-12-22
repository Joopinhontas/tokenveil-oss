//! The central guarantee: a secret placed anywhere in a request never reaches
//! the provider, the activity record or the client's error messages.
#![allow(clippy::unwrap_used)]

mod support;

use serde_json::{json, Value};
use std::sync::Arc;
use support::*;

use tv_core::{DetectOptions, Engine, EngineError, EntityType, Outcome, Span};

/// Where a string can be replaced: a JSON pointer, and whether it names the
/// key itself or its value.
#[derive(Debug, Clone)]
struct Position {
    pointer: String,
    key: bool,
    /// Inside a string that holds JSON.
    nested: Option<Box<Position>>,
}

fn positions(value: &Value, pointer: &str, out: &mut Vec<Position>) {
    let at = |pointer: &str, key, nested| Position {
        pointer: pointer.to_owned(),
        key,
        nested,
    };
    match value {
        Value::Object(members) => {
            for (key, inner) in members {
                let path = format!("{pointer}/{}", key.replace('~', "~0").replace('/', "~1"));
                out.push(at(&path, true, None));
                positions(inner, &path, out);
            }
        }
        Value::Array(items) => {
            for (i, inner) in items.iter().enumerate() {
                positions(inner, &format!("{pointer}/{i}"), out);
            }
        }
        Value::String(text) => {
            out.push(at(pointer, false, None));
            if let Ok(inner @ Value::Object(_)) = serde_json::from_str(text) {
                let mut found = Vec::new();
                positions(&inner, "", &mut found);
                for position in found {
                    out.push(at(pointer, false, Some(Box::new(position))));
                }
            }
        }
        Value::Number(_) => out.push(at(pointer, false, None)),
        _ => {}
    }
}

fn plant(body: &mut Value, position: &Position, secret: &str) {
    if position.key {
        let (parent, key) = position.pointer.rsplit_once('/').unwrap();
        let key = key.replace("~1", "/").replace("~0", "~");
        let members = body.pointer_mut(parent).unwrap().as_object_mut().unwrap();
        let value = members.remove(&key).unwrap();
        members.insert(secret.to_owned(), value);
        return;
    }
    let target = body.pointer_mut(&position.pointer).unwrap();
    *target = match &position.nested {
        Some(inner) => {
            let mut parsed: Value = serde_json::from_str(target.as_str().unwrap()).unwrap();
            plant(&mut parsed, inner, secret);
            parsed.to_string().into()
        }
        None if target.is_number() && secret.bytes().all(|b| b.is_ascii_digit()) => {
            secret.parse::<u64>().unwrap().into()
        }
        None => secret.into(),
    };
}

/// Fields that stay intact when their value is a plain identifier, because
/// providers accept nothing else there: see "Limits" in docs/gateway.md.
fn is_documented_identifier(position: &Position, secret: &str) -> bool {
    let innermost = std::iter::successors(Some(position), |p| p.nested.as_deref())
        .last()
        .unwrap();
    let path = &innermost.pointer;
    let last = path.rsplit('/').next().unwrap();
    let parent = path.rsplit('/').nth(1).unwrap_or_default();
    let identifier = secret
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let tool_name = !innermost.key && matches!(last, "name" | "tool_name");
    let in_schema = path.contains("schema/") || path.contains("parameters/");
    let property = in_schema && (innermost.key || parent == "required");
    let limit = last == "max_tokens" && secret.bytes().all(|b| b.is_ascii_digit());
    identifier && (tool_name || property || limit)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_secret_leaves_from_any_position() {
    let tasks: Vec<_> = requests()
        .into_iter()
        .map(|(path, template)| tokio::spawn(try_every_position(path, template)))
        .collect();
    for task in tasks {
        task.await.unwrap();
    }
}

async fn try_every_position(path: &'static str, template: Value) {
    let setup = gateway(Options::default(), |_| json_reply(&json!({"ok": true}))).await;
    let mut found = Vec::new();
    positions(&template, "", &mut found);
    let (mut sent, mut blocked, mut exempt) = (0, 0, 0);
    for position in &found {
        for (_, secret) in secrets() {
            let texts = [
                secret.clone(),
                format!("before {secret} after"),
                format!("glued{secret}glued"),
            ];
            for text in texts {
                if is_documented_identifier(position, &text) {
                    exempt += 1;
                    continue;
                }
                let mut body = template.clone();
                plant(&mut body, position, &text);
                let (status, answer) = setup.post(path, &body).await;
                let context = format!("{path} {position:?}");
                if status.is_success() {
                    sent += 1;
                    assert_clean(&setup.last().everything(), &context);
                } else {
                    blocked += 1;
                    assert_clean(&answer, &context);
                }
                assert_eq!(setup.count(), sent, "blocked but sent: {context}");
            }
        }
    }
    println!("{path}: {sent} sent, {blocked} blocked, {exempt} exempt");
    assert!(sent > 10 * blocked && sent > 5 * exempt, "{path}");
    let log = setup.log.0.lock().unwrap();
    assert_eq!(log.len(), sent + blocked);
    assert_clean(&format!("{log:?}"), "activity");
    assert_clean(&serde_json::to_string(&*log).unwrap(), "activity");
}

/// Without secrets, the provider receives the very bytes of the client.
#[tokio::test]
async fn clean_requests_are_unchanged() {
    let setup = gateway(Options::default(), |_| json_reply(&json!({"ok": true}))).await;
    for (path, mut body) in requests() {
        for identifier in ["user", "safety_identifier"] {
            // Always replaced: see the next test.
            body.as_object_mut().unwrap().remove(identifier);
        }
        let pretty = serde_json::to_string_pretty(&body).unwrap();
        let (status, answer) = setup.post_raw(path, pretty.clone()).await;
        assert!(status.is_success(), "{path}: {answer}");
        assert_eq!(setup.last().body, pretty.as_bytes(), "{path}");
    }
    assert!(setup.outcomes().iter().all(|o| *o == Outcome::Sent));
}

#[tokio::test]
async fn user_identifiers_are_replaced_even_if_not_detected() {
    let setup = gateway(Options::default(), |_| json_reply(&json!({"ok": true}))).await;
    let body =
        json!({"model": "gpt-5.5", "input": "hi", "user": "jdoe", "safety_identifier": "jdoe"});
    setup.post("/openai/v1/responses", &body).await;
    assert!(!setup.last().everything().contains("jdoe"));
}

/// Finds a value only where its field gives it away, like a real engine with a
/// password that looks like a word.
struct Labelled(String);

impl Engine for Labelled {
    fn version(&self) -> &str {
        "labelled"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let label = "password: ";
        let labelled = format!("{label}{}", self.0);
        text.match_indices(&labelled)
            .map(|(start, all)| {
                Ok(Span {
                    start: start + label.len(),
                    end: start + all.len(),
                    entity: EntityType::new("PASSWORD")?,
                    score: 1.0,
                })
            })
            .collect()
    }
}

#[tokio::test]
async fn a_value_found_once_is_masked_everywhere() {
    let secret = "correcthorse7battery";
    let elsewhere = [
        secret.to_owned(),
        format!("it is {secret}."),
        format!("https://host/?key={secret}&b=1"),
        format!("DB_{secret}_OLD"),
        format!("\"{secret}\\n\""),
    ];
    for text in elsewhere {
        assert!(!sent_with(secret, &text).await.contains(secret), "{text}");
    }
}

#[tokio::test]
async fn a_value_found_once_is_masked_between_letters() {
    let secret = "correcthorse7battery";
    let text = format!("pre{secret}post");
    assert!(!sent_with(secret, &text).await.contains(secret));
}

/// What leaves when `secret` is found in one field, and is also in `text`.
async fn sent_with(secret: &str, text: &str) -> String {
    let options = Options {
        engine: Arc::new(Labelled(secret.into())),
        ..Options::default()
    };
    let setup = gateway(options, |_| json_reply(&json!({"ok": true}))).await;
    let body = json!({"model": "claude-opus-5-5", "messages": [
        {"role": "user", "content": text},
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": "toolu_01", "name": "Login", "input": {"password": secret, "note": text}}]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_01", "content": text}]}]});
    let (status, _) = setup.post("/anthropic/v1/messages", &body).await;
    assert!(status.is_success());
    setup.last().everything()
}
