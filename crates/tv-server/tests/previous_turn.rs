//! "20/11/2001" alone is a date. After "what is the date of birth?", it is
//! personal data: every route that masks gives the engine what was said before.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{App, Client, ASKED};
use serde_json::{json, Value};

const ANSWER: &str = "20/11/2001";
const MASKED: &str = "<DATE_OF_BIRTH_1>";

async fn ready() -> (App, Client) {
    let app = App::new();
    let mut admin = app.admin().await;
    let form = json!({
        "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
    });
    admin.post("/api/admin/connections", form).await.ok();
    let alice = app.user(&mut admin, "alice").await;
    (app, alice)
}

async fn chat(user: &mut Client, body: Value) -> String {
    let id = user.post("/api/conversations", body).await.ok()["id"].clone();
    format!("/api/conversations/{id}")
}

async fn preview(user: &mut Client, chat: &str, content: &str) -> Value {
    let body = json!({ "content": content });
    let path = format!("{chat}/anonymize-preview");
    user.post(&path, body).await.ok()["anonymized"].clone()
}

#[tokio::test]
async fn an_answer_is_masked_the_same_in_the_preview_and_in_the_chat() {
    let (app, mut alice) = ready().await;
    let path = chat(&mut alice, json!({})).await;
    let messages = format!("{path}/messages");
    assert_eq!(preview(&mut alice, &path, ANSWER).await, ANSWER);

    // The AI asks, with a name that only the restored reply holds.
    alice
        .post(&messages, json!({ "content": ASKED }))
        .await
        .ok();
    assert_eq!(preview(&mut alice, &path, ANSWER).await, MASKED);
    let sent = alice.post(&messages, json!({ "content": ANSWER })).await;
    assert_eq!(sent.ok()["user_message_anonymized"], MASKED);
    assert_eq!(app.ai.last().turns.last().unwrap(), MASKED);
}

#[tokio::test]
async fn an_answer_given_in_clear_is_masked_with_the_next_message() {
    let (app, mut alice) = ready().await;
    let path = chat(&mut alice, json!({})).await;
    let messages = format!("{path}/messages");
    for text in [ASKED, ANSWER] {
        let clear = json!({ "content": text, "anonymize": false });
        alice.post(&messages, clear).await.ok();
    }
    let shown = preview(&mut alice, &path, "Now in private").await;
    let next = json!({ "content": "Now in private" });
    let sent = alice.post(&messages, next).await.ok();
    assert_eq!(sent["user_message_anonymized"], shown);
    let turns = app.ai.last().turns;
    assert_eq!(turns[2], MASKED);
    assert_eq!(turns[3], format!("Echo: {MASKED}"));
}

#[tokio::test]
async fn an_answer_is_masked_after_a_question_without_a_reply() {
    let (app, mut alice) = ready().await;
    let path = chat(&mut alice, json!({})).await;
    let messages = format!("{path}/messages");
    let cut = json!({ "content": format!("CUT {ASKED}") });
    assert!(!alice.post(&messages, cut).await.status.is_success());
    assert_eq!(preview(&mut alice, &path, ANSWER).await, MASKED);
    alice
        .post(&messages, json!({ "content": ANSWER }))
        .await
        .ok();
    assert!(app
        .ai
        .last()
        .turns
        .iter()
        .all(|turn| !turn.contains(ANSWER)));
}

#[tokio::test]
async fn an_answer_is_masked_in_an_editor_even_with_an_open_file() {
    let (app, mut alice) = ready().await;
    let mut editor = alice.program().await;
    let body = json!({
        "messages": [
            { "role": "user", "content": "Help me." },
            { "role": "assistant", "content": ASKED },
            { "role": "user", "content": ANSWER },
        ],
        "context": "let owner = \"Max Morel\";",
    });
    editor.post("/api/extension/chat", body).await.ok();
    let turns = app.ai.last().turns;
    let file = "[Current file]\n```\nlet owner = \"<PERSON_2>\";\n```\n\n";
    assert_eq!(turns.last().unwrap(), &format!("{file}{MASKED}"));
}

#[tokio::test]
async fn a_text_masked_alone_can_come_with_what_it_answers() {
    let (_app, mut alice) = ready().await;
    let body = json!({ "content": ANSWER, "previous": ASKED });
    let shared = alice.post("/api/mapping-share", body).await.ok();
    assert_eq!(shared["anonymized"], MASKED);

    let mut program = alice.program().await;
    let body = json!({ "text": ANSWER, "previous": ASKED });
    let masked = program.post("/api/v1/anonymize", body).await.ok();
    assert_eq!(masked["anonymized_text"], MASKED);
    assert_eq!(masked["detected"], json!({ "DATE_OF_BIRTH": 1 }));
}

#[tokio::test]
async fn the_preview_of_a_project_shows_what_the_first_message_sends() {
    let (app, mut alice) = ready().await;
    let form = json!({ "name": "p", "instructions": "Write for Max Morel." });
    let project = alice.post("/api/projects", form).await.ok()["id"].clone();
    let item = json!({ "name": ASKED, "content": ANSWER });
    let items = format!("/api/projects/{project}/items");
    alice.post(&items, item).await.ok();

    let question = "Zoé Lebrun knows Max Morel.";
    let body = json!({ "content": question, "project_id": project });
    let new = "/api/conversations/0/anonymize-preview";
    let shown = alice.post(new, body.clone()).await.ok()["anonymized"].clone();
    assert_eq!(shown, "<PERSON_2> knows <PERSON_1>.");
    let path = chat(&mut alice, json!({ "project_id": project })).await;
    assert_eq!(preview(&mut alice, &path, question).await, shown);
    let message = json!({ "content": question });
    let sent = alice.post(&format!("{path}/messages"), message).await.ok();
    assert_eq!(sent["user_message_anonymized"], shown);
    let system = app.ai.last().system;
    assert!(!system.contains(ANSWER), "the name of an item is context");

    // The same right as for sending, and the same answer without it.
    let mut root = app.visitor();
    root.sign_in("root").await.ok();
    let refused = root.post(new, body.clone()).await;
    assert_eq!(refused.refused(409), "project_unavailable");
    let unknown = json!({ "content": question, "project_id": 999 });
    assert_eq!(
        root.post(new, unknown).await.refused(409),
        "project_unavailable"
    );

    // A preview stops where sending stops.
    let item = json!({ "name": "broken", "content": "MODEL-DOWN" });
    alice.post(&items, item).await.ok();
    assert_eq!(alice.post(new, body).await.refused(503), "detection_failed");
}
