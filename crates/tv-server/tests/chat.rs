//! Conversations: what reaches the provider, what is stored, what is shown.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::http::Method;
use common::{App, Client};
use http_body_util::BodyExt;
use serde_json::{json, Value};

const QUESTION: &str = "Who is Zoé Lebrun, alice.martin@example.com?";
const MASKED: &str = "Who is <PERSON_1>, <EMAIL_ADDRESS_1>?";

/// An instance with a company connection and one employee.
async fn ready() -> (App, Client, Client) {
    let app = App::new();
    let mut admin = app.admin().await;
    connect(&mut admin, "claude", "Contract", "good").await;
    let alice = app.user(&mut admin, "alice").await;
    (app, admin, alice)
}

async fn connect(admin: &mut Client, provider: &str, name: &str, key: &str) -> String {
    let form = json!({
        "provider": provider, "name": name, "credentials": { "api_key": key },
    });
    let answer = admin.post("/api/admin/connections", form).await.ok();
    answer["id"].as_i64().unwrap().to_string()
}

async fn start(user: &mut Client) -> String {
    let answer = user.post("/api/conversations", json!({})).await.ok();
    format!("/api/conversations/{}/messages", answer["id"])
}

fn events(text: &str) -> Vec<Value> {
    text.split("\n\n")
        .filter_map(|event| event.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect()
}

#[tokio::test]
async fn a_message_is_masked_sent_restored_and_stored() {
    let (app, mut admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let answer = alice.post(&path, json!({ "content": QUESTION })).await.ok();
    assert_eq!(answer["assistant_message"], format!("Echo: {QUESTION}"));
    assert_eq!(answer["user_message_anonymized"], MASKED);
    assert_eq!(
        answer["assistant_message_anonymized"],
        format!("Echo: {MASKED}")
    );
    assert_eq!(
        (&answer["source"], &answer["connection"], &answer["model"]),
        (&json!("company"), &json!("Contract"), &json!("big-2"))
    );
    let seen = app.ai.last();
    assert_eq!(seen.turns, [MASKED]);
    assert!(seen.system.contains("in French"));

    // Same values, same tokens, history included.
    let body = json!({ "content": "And Zoé Lebrun with Max Morel?" });
    alice.post(&path, body).await.ok();
    let seen = app.ai.last();
    assert_eq!(
        seen.turns,
        [
            MASKED,
            &format!("Echo: {MASKED}"),
            "And <PERSON_1> with <PERSON_2>?"
        ]
    );
    let messages = alice.get(&path).await.ok();
    assert_eq!(messages.as_array().unwrap().len(), 4);
    assert_eq!(messages[0]["content"], QUESTION);
    assert_eq!(messages[1]["content"], format!("Echo: {QUESTION}"));
    assert_eq!(messages[1]["source"], "company");

    let list = alice.get("/api/conversations").await.ok();
    assert_eq!(list[0]["title"], QUESTION, "first message names it");
    assert_eq!(list[0]["project_id"], Value::Null);

    // Reports hold counts and no value.
    let activity = admin.get("/api/admin/activity").await.ok();
    assert_eq!(activity[0]["outcome"]["status"], "sent");
    assert_eq!(activity[0]["counts"], json!({ "PERSON": 2 }));
    assert!(!activity.to_string().contains("Morel"));
    let usage = admin.get("/api/admin/usage?group_by=user").await.ok();
    assert_eq!(usage[0]["label"], "alice");
    assert_eq!(
        (&usage[0]["requests"], &usage[0]["input_tokens"]),
        (&json!(2), &json!(20))
    );
}

#[tokio::test]
async fn a_stream_never_shows_half_a_token() {
    let (_app, _, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let answer = alice
        .post(&format!("{path}/stream"), json!({ "content": QUESTION }))
        .await;
    assert_eq!(answer.headers["content-type"], "text/event-stream");
    let events = events(&answer.text());
    let (last, texts) = events.split_last().unwrap();
    assert!(!texts.is_empty());
    for event in texts {
        let text = event["text"].as_str().unwrap();
        assert!(format!("Echo: {QUESTION}").starts_with(text), "{text}");
    }
    assert_eq!(last["done"], true);
    assert_eq!(last["text"], format!("Echo: {QUESTION}"));
    assert_eq!(last["text_anonymized"], format!("Echo: {MASKED}"));
    assert_eq!(last["user_message_anonymized"], MASKED);
    assert_eq!(last["source"], "company");
}

#[tokio::test]
async fn nothing_is_sent_or_stored_when_detection_fails() {
    let (app, mut admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let body = json!({ "content": "MODEL-DOWN Zoé Lebrun" });
    for path in [path.clone(), format!("{path}/stream")] {
        let code = alice.post(&path, body.clone()).await.refused(503);
        assert_eq!(code, "detection_failed");
    }
    let preview = path.replace("/messages", "/anonymize-preview");
    alice.post(&preview, body).await.refused(503);
    assert!(app.ai.seen().is_empty());
    assert_eq!(alice.get(&path).await.ok(), json!([]));
    let activity = admin.get("/api/admin/activity").await.ok();
    assert_eq!(
        activity[0]["outcome"],
        json!({ "status": "blocked", "reason": "detection_failed" })
    );
}

#[tokio::test]
async fn messages_in_clear_are_explicit_audited_and_masked_later() {
    let (app, mut admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let clear = json!({ "content": "I am Zoé Lebrun", "anonymize": false });
    alice.post(&path, clear).await.ok();
    assert_eq!(app.ai.last().turns, ["I am Zoé Lebrun"]);
    let audit = admin.get("/api/admin/audit-log?event=all").await.ok();
    assert!(audit.to_string().contains("message.clear"));

    alice.post(&path, json!({ "content": "Hello" })).await.ok();
    assert_eq!(
        app.ai.last().turns,
        ["I am <PERSON_1>", "Echo: I am <PERSON_1>", "Hello"]
    );
    let messages = alice.get(&path).await.ok();
    assert_eq!(messages[0]["content"], "I am Zoé Lebrun");
    assert_eq!(messages[0]["clear"], true);
}

#[tokio::test]
async fn provider_failures_are_explained_and_recorded() {
    let (_app, mut admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let code = alice.post(&path, json!({ "content": "CUT" })).await;
    assert_eq!(code.refused(502), "interrupted");
    let messages = alice.get(&path).await.ok();
    assert_eq!(messages.as_array().unwrap().len(), 1, "the question stays");
    let answer = alice
        .post(&format!("{path}/stream"), json!({ "content": "CUT" }))
        .await;
    let last = events(&answer.text()).pop().unwrap();
    assert_eq!(last["code"], "interrupted");

    // A value at the very end of what was received is shown all the same.
    let cut = json!({ "content": "CUT Zoé Lebrun" });
    let answer = alice.post(&format!("{path}/stream"), cut).await;
    let last = events(&answer.text()).pop().unwrap();
    assert_eq!(last["code"], "interrupted");
    assert!(last["text"].as_str().unwrap().ends_with("CUT Zoé Lebrun"));

    // A contract that stops working: clear message, warning for the admin, and
    // no switch to the other connection.
    let id = connect(&mut admin, "openai", "Second", "good").await;
    let revoked = json!({ "credentials": { "api_key": "revoked" } });
    let first = admin.get("/api/admin/connections").await.ok()[0]["id"].clone();
    let first = format!("/api/admin/connections/{first}");
    admin.patch(&first, revoked).await.ok();
    let answer = alice.post(&path, json!({ "content": "Hi" })).await;
    assert!(answer.text().contains("administrator"), "{}", answer.text());
    assert_eq!(answer.refused(502), "invalid_credentials");
    let connections = admin.get("/api/admin/connections").await.ok();
    assert_eq!(connections[0]["state"], "revoked");
    assert_eq!(connections[1]["id"].to_string(), id);
    assert_eq!(connections[1]["state"], "ok");
    let health = admin.get("/api/admin/health").await.ok();
    let check = health.as_array().unwrap().iter();
    let check = check
        .clone()
        .find(|check| check["id"] == "provider")
        .unwrap();
    assert_eq!(check["state"], "error");
    assert_eq!(check["code"], "connection_failing");
    assert_eq!(check["about"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_reply_cut_by_the_reader_is_kept() {
    let limit = Duration::from_secs(20);
    tokio::time::timeout(limit, cut_by_the_reader())
        .await
        .expect("the reply never came");
}

async fn cut_by_the_reader() {
    let (app, _, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let mut body = alice
        .open(
            Method::POST,
            &format!("{path}/stream"),
            json!({ "content": "SLOW Zoé Lebrun." }),
        )
        .await;
    // The full stop matters: a value at the end of what was received waits for
    // the character that follows it.
    let whole = "Echo: SLOW Zoé Lebrun.";
    let mut received = String::new();
    while !received.contains(whole) {
        let frame = body.frame().await.unwrap().unwrap();
        received += std::str::from_utf8(frame.data_ref().unwrap()).unwrap();
    }
    drop(body);
    for _ in 0..100 {
        let messages = alice.get(&path).await.ok();
        if messages.as_array().unwrap().len() == 2 {
            assert_eq!(messages[1]["content"], whole);
            assert_eq!(app.ai.seen().len(), 1);
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the partial reply was lost");
}

#[tokio::test]
async fn conversations_belong_to_one_user() {
    let (app, mut admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    alice.post(&path, json!({ "content": QUESTION })).await.ok();
    let one = path.trim_end_matches("/messages").to_owned();
    let hello = json!({ "content": "hello" });
    let mut bob = app.user(&mut admin, "bob").await;
    // Not even for an administrator.
    for other in [&mut bob, &mut admin] {
        other.get(&path).await.refused(404);
        other.post(&path, hello.clone()).await.refused(404);
        other
            .post(&format!("{path}/stream"), hello.clone())
            .await
            .refused(404);
        let preview = format!("{one}/anonymize-preview");
        other.post(&preview, hello.clone()).await.refused(404);
        other
            .patch(&one, json!({ "title": "x" }))
            .await
            .refused(404);
        other.delete(&one).await.refused(404);
        assert_eq!(other.get("/api/conversations").await.ok(), json!([]));
    }
    assert_eq!(app.ai.seen().len(), 1);
    alice
        .patch(&one, json!({ "title": "Mine", "favorite": true }))
        .await
        .ok();
    let list = alice.get("/api/conversations").await.ok();
    assert_eq!(
        (&list[0]["title"], &list[0]["favorite"]),
        (&json!("Mine"), &json!(1))
    );
    alice.delete(&one).await.ok();
    alice.get(&path).await.refused(404);
}

#[tokio::test]
async fn a_new_account_does_not_read_the_activity_of_the_one_before() {
    let (app, mut admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let body = json!({ "content": "Hello" });
    alice.post(&path, body.clone()).await.ok();
    let count = |list: Value| list.as_array().unwrap().len();
    assert_eq!(count(alice.get("/api/activity").await.ok()), 1);

    admin.delete("/api/admin/users/alice").await.ok();
    let mut other = app.user(&mut admin, "Alice").await;
    assert_eq!(other.get("/api/activity").await.ok(), json!([]));
    let path = start(&mut other).await;
    other.post(&path, body).await.ok();
    assert_eq!(count(other.get("/api/activity").await.ok()), 1);
    // Administrators keep the whole of it.
    assert_eq!(count(admin.get("/api/admin/activity").await.ok()), 2);
}

#[tokio::test]
async fn an_editor_keeps_its_own_history() {
    let (app, _, mut alice) = ready().await;
    let mut editor = alice.program().await;
    let chat = json!({
        "messages": [
            { "role": "user", "content": "I am Max Morel" },
            { "role": "assistant", "content": "Hello Max Morel" },
            { "role": "user", "content": "And Zoé Lebrun?" },
        ],
        "context": "owner = alice.martin@example.com",
        "conversation_id": "abc",
    });
    let answer = editor
        .post("/api/extension/chat/stream", chat.clone())
        .await;
    let last = events(&answer.text()).pop().unwrap();
    let seen = app.ai.last();
    assert_eq!(seen.turns[..2], ["I am <PERSON_1>", "Hello <PERSON_1>"]);
    assert!(!format!("{seen:?}").contains("Morel"));
    assert!(last["text"].as_str().unwrap().ends_with("And Zoé Lebrun?"));
    // Only what the reply quotes: the rest of the mapping stays here.
    assert_eq!(
        last["mapping"],
        json!({ "<PERSON_2>": "Zoé Lebrun", "<EMAIL_ADDRESS_1>": "alice.martin@example.com" })
    );
    let answer = editor.post("/api/extension/chat", chat).await.ok();
    assert!(answer["content"].as_str().unwrap().contains("Zoé Lebrun"));
    alice
        .post("/api/extension/chat", json!({ "messages": [] }))
        .await
        .refused(401);
}

/// A page that is loaded again must not present half an answer as a whole.
#[tokio::test]
async fn a_reply_that_was_cut_says_so_for_good() {
    let (_app, _admin, mut alice) = ready().await;
    let path = start(&mut alice).await;
    let reply = alice.post(&path, json!({ "content": "ENDLESS" })).await;
    assert_eq!(reply.ok()["truncated"], true);
    alice.post(&path, json!({ "content": "Hello" })).await.ok();
    let stored = alice.get(&path).await.ok();
    let cut: Vec<&Value> = stored.as_array().unwrap().iter().collect();
    let cut: Vec<bool> = cut.iter().map(|m| m["truncated"] == true).collect();
    assert_eq!(cut, [false, true, false, false]);
}
