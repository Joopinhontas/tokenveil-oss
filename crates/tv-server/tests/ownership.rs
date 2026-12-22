//! One user against another: nothing that belongs to somebody else can be read,
//! changed or removed, whatever the role. Then what the database file shows.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::HashMap;
use std::path::Path;

use axum::http::Method;
use common::{App, Client};
use serde_json::{json, Value};
use tv_server::{route_list, Access};

const NAME: &str = "Zoé Lebrun";

async fn ready() -> (App, Client, Client) {
    let app = App::new();
    let mut admin = app.admin().await;
    let form = json!({
        "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
    });
    admin.post("/api/admin/connections", form).await.ok();
    let alice = app.user(&mut admin, "alice").await;
    (app, admin, alice)
}

/// Everything alice owns, as she sees it.
async fn belongings(alice: &mut Client, conversation: &str) -> Vec<Value> {
    let mut all = Vec::new();
    for path in [
        "/api/conversations",
        &format!("/api/conversations/{conversation}/messages"),
        "/api/keys",
        "/api/custom-terms",
        "/api/mapping-share",
        "/api/account",
        "/api/projects",
        "/api/memory",
    ] {
        all.push(alice.get(path).await.ok());
    }
    all
}

#[tokio::test]
async fn nobody_touches_what_belongs_to_somebody_else() {
    let (app, mut admin, mut alice) = ready().await;
    let conversation = alice.post("/api/conversations", json!({})).await.ok()["id"].to_string();
    let messages = format!("/api/conversations/{conversation}/messages");
    let hello = json!({ "content": format!("Hello {NAME}") });
    alice.post(&messages, hello).await.ok();
    let key = alice.post("/api/keys", json!({ "label": "ci" })).await.ok()["id"].to_string();
    let term = json!({ "term": "Projet Fictif", "label": "PROJECT", "is_regex": false });
    let term = alice.post("/api/custom-terms", term).await.ok()["id"].to_string();
    let share = json!({ "content": NAME, "export_allowed": true });
    let share = alice.post("/api/mapping-share", share).await.ok()["share_code"]
        .as_str()
        .unwrap()
        .to_owned();
    let project = json!({ "name": NAME, "instructions": NAME });
    let project = alice.post("/api/projects", project).await.ok()["id"].to_string();
    let items = format!("/api/projects/{project}/items");
    let item = json!({ "name": NAME, "content": NAME });
    let item = alice.post(&items, item).await.ok()["id"].to_string();
    let allowed = json!({ "allowed": true });
    admin.post("/api/admin/memory-policy", allowed).await.ok();
    let on = Some(json!({ "on": true }));
    alice.send(Method::PUT, "/api/memory", on).await.ok();
    let line = json!({ "text": NAME, "project_id": null });
    let line = alice.post("/api/memory/lines", line).await.ok()["id"].to_string();
    let mine = belongings(&mut alice, &conversation).await;

    let owned = HashMap::from([
        ("/api/conversations/{id}", &conversation),
        ("/api/keys/{id}", &key),
        ("/api/custom-terms/{id}", &term),
        ("/api/mapping-share/{code}", &share),
        ("/api/projects/{id}", &project),
        ("/api/memory/lines/{id}", &line),
    ]);
    let mut bob = app.user(&mut admin, "bob").await;
    let mut checked = 0;
    for (method, path, access) in route_list() {
        let Some(opening) = path.find('{') else {
            continue;
        };
        // Administration routes are closed to users by the other test. The
        // accounts, those of the connectors included, are always those of the
        // user who asks, and the files of Python are the same for everybody.
        let shared = ["/api/account/", "/api/python/", "/api/connectors/"];
        let nobody = shared.iter().any(|start| path.starts_with(start));
        if access != Access::User || nobody {
            continue;
        }
        let closing = path.find('}').unwrap() + 1;
        let id = owned
            .get(&path[..closing])
            .unwrap_or_else(|| panic!("no test for {path}"));
        let path = format!("{}{id}{}", &path[..opening], &path[closing..]);
        let path = path.replace("{item}", &item).replace("{step}", "1");
        let body = json!({
            "content": "x", "title": "x", "name": "x", "instructions": "x", "username": "bob",
            "up_to": 1, "page": "x", "state": "running", "text": "x",
        });
        let body = (method != Method::GET).then_some(body);
        // Administrators have no right on private data either. Terms are the
        // exception: they manage them.
        let others = if path.contains("custom-terms") {
            vec![&mut bob]
        } else {
            vec![&mut bob, &mut admin]
        };
        for other in others {
            let answer = other.send(method.clone(), &path, body.clone()).await;
            let status = answer.status.as_u16();
            assert!(matches!(status, 403 | 404), "{method} {path}: {status}");
            assert!(!answer.text().contains(NAME));
        }
        checked += 1;
    }
    assert!(checked >= 29, "{checked}");
    assert_eq!(belongings(&mut alice, &conversation).await, mine);
    for list in [
        "/api/conversations",
        "/api/keys",
        "/api/mapping-share",
        "/api/projects",
    ] {
        assert_eq!(bob.get(list).await.ok(), json!([]), "{list}");
    }
}

#[tokio::test]
async fn a_token_number_is_never_reused_after_a_failure() {
    let (app, _admin, mut alice) = ready().await;
    let id = alice.post("/api/conversations", json!({})).await.ok()["id"].clone();
    let path = format!("/api/conversations/{id}/messages");
    // The value left, then the provider broke the reply.
    let cut = json!({ "content": format!("CUT {NAME}") });
    alice.post(&path, cut.clone()).await.refused(502);
    alice.post(&format!("{path}/stream"), cut).await;
    assert!(app.ai.last().turns.last().unwrap().contains("<PERSON_1>"));

    let next = json!({ "content": "Max Morel" });
    let answer = alice.post(&path, next).await.ok();
    assert!(app.ai.last().turns.last().unwrap().ends_with("<PERSON_2>"));
    assert!(answer["assistant_message"]
        .as_str()
        .unwrap()
        .ends_with("Max Morel"));
    let again = json!({ "content": NAME });
    let answer = alice.post(&path, again).await.ok();
    assert!(answer["assistant_message"]
        .as_str()
        .unwrap()
        .ends_with(NAME));
    assert!(app.ai.last().turns.last().unwrap().ends_with("<PERSON_1>"));
}

fn assert_absent(directory: &Path, text: &str) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_absent(&path, text);
        } else {
            let bytes = std::fs::read(&path).unwrap();
            let found = bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes());
            assert!(!found, "{text} is readable in {}", path.display());
        }
    }
}

#[tokio::test]
async fn the_database_file_never_shows_what_was_typed() {
    let (app, mut admin, mut alice) = ready().await;
    // Named after its first message, named by hand, then renamed.
    let question = format!("Ticket de {NAME}, confidentiel");
    let id = alice.post("/api/conversations", json!({})).await.ok()["id"].clone();
    let path = format!("/api/conversations/{id}/messages");
    let body = json!({ "content": question });
    alice.post(&path, body).await.ok();
    let titled = json!({ "title": format!("Chez {NAME}") });
    let other = alice.post("/api/conversations", titled).await.ok()["id"].clone();
    let list = alice.get("/api/conversations").await;
    assert!(list.text().contains(&question) && list.text().contains("Chez"));
    let renamed = json!({ "title": "Dossier Max Morel" });
    alice
        .patch(&format!("/api/conversations/{other}"), renamed)
        .await
        .ok();
    let term = json!({ "term": "Projet Fictif", "label": "PROJECT", "is_regex": false });
    admin.post("/api/custom-terms", term).await.ok();
    for text in [NAME, "confidentiel", "Max Morel", "Projet Fictif"] {
        assert_absent(app.dir.path(), text);
    }
}
