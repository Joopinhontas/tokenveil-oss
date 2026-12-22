//! Projects: who may open them, what stays after a removal, what the files on
//! disk show. The content of the requests is in `project_chat.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;

use axum::http::Method;
use common::{App, Client};
use serde_json::{json, Value};

const PROJECTS: &str = "/api/projects";
const POLICY: &str = "/api/admin/projects-policy";

async fn ready() -> (App, Client, Client, Client) {
    let app = App::new();
    let mut admin = app.admin().await;
    let form = json!({
        "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
    });
    admin.post("/api/admin/connections", form).await.ok();
    let alice = app.user(&mut admin, "alice").await;
    let bob = app.user(&mut admin, "bob").await;
    (app, admin, alice, bob)
}

/// A project of `user` with one item, and the paths of both.
async fn project(user: &mut Client) -> (String, String) {
    let form = json!({
        "name": "Dossier Fictif", "description": "Pour Max Morel",
        "instructions": "Answer for Zoé Lebrun",
    });
    let id = user.post(PROJECTS, form).await.ok()["id"].clone();
    let path = format!("{PROJECTS}/{id}");
    let item = json!({ "name": "notes", "content": "Max Morel likes tea" });
    let item = user.post(&format!("{path}/items"), item).await.ok()["id"].clone();
    (path.clone(), format!("{path}/items/{item}"))
}

async fn share(owner: &mut Client, path: &str, everyone: Value, members: Value) {
    let body = json!({ "everyone": everyone, "members": members });
    let path = format!("{path}/members");
    owner.send(Method::PUT, &path, Some(body)).await.ok();
}

/// Status of every route of a project, with a body that would be accepted.
async fn try_everything(user: &mut Client, path: &str, item: &str) -> Vec<(String, u16)> {
    let mut statuses = Vec::new();
    for (method, path, body) in [
        ("GET", path.to_owned(), None),
        ("GET", format!("{path}/items"), None),
        ("GET", item.to_owned(), None),
        ("GET", format!("{path}/members"), None),
        ("GET", format!("{path}/chats"), None),
        ("PATCH", path.to_owned(), Some(json!({ "starred": true }))),
        ("PATCH", path.to_owned(), Some(json!({ "name": "Other" }))),
        (
            "POST",
            format!("{path}/items"),
            Some(json!({ "name": "n", "content": "c" })),
        ),
        ("DELETE", item.to_owned(), None),
        (
            "PUT",
            format!("{path}/members"),
            Some(json!({ "everyone": "use" })),
        ),
        ("DELETE", path.to_owned(), None),
    ] {
        let name = format!("{method} {path}");
        let method: Method = method.parse().unwrap();
        let answer = user.send(method, &path, body).await;
        statuses.push((name, answer.status.as_u16()));
    }
    statuses
}

fn assert_all(statuses: &[(String, u16)], expected: &[u16]) {
    assert_eq!(statuses.len(), expected.len());
    for ((name, status), expected) in statuses.iter().zip(expected) {
        assert_eq!(status, expected, "{name}");
    }
}

#[tokio::test]
async fn a_project_lives_and_is_private() {
    let (_app, mut admin, mut alice, mut bob) = ready().await;
    let (path, item) = project(&mut alice).await;
    let read = alice.get(&path).await.ok();
    assert_eq!(read["name"], "Dossier Fictif");
    assert_eq!(read["instructions"], "Answer for Zoé Lebrun");
    assert_eq!(
        (
            &read["role"],
            &read["shared"],
            &read["items"],
            &read["tokens"]
        ),
        (&json!("owner"), &json!(false), &json!(1), &json!(7))
    );
    assert_eq!(
        alice.get(&item).await.ok()["content"],
        "Max Morel likes tea"
    );

    let change = json!({ "starred": true, "archived": true, "name": " New\nname " });
    let changed = alice.patch(&path, change).await.ok();
    assert_eq!(changed["name"], "New name");
    assert_eq!(
        (&changed["starred"], &changed["archived"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(changed["description"], "Pour Max Morel", "left as it was");

    for body in [json!({ "name": " " }), json!({ "name": "x".repeat(81) })] {
        alice.post(PROJECTS, body).await.refused(400);
    }
    let empty = json!({ "name": "x", "content": " \n" });
    alice
        .post(&format!("{path}/items"), empty)
        .await
        .refused(400);
    let large = json!({ "name": "x", "content": "x".repeat(2 * 1024 * 1024 + 1) });
    alice
        .post(&format!("{path}/items"), large)
        .await
        .refused(413);

    // Not even an administrator learns that it exists.
    for other in [&mut bob, &mut admin] {
        assert_all(&try_everything(other, &path, &item).await, &[404; 11]);
        assert_eq!(other.get(PROJECTS).await.ok(), json!([]));
    }
    alice.delete(&item).await.ok();
    alice.get(&item).await.refused(404);
    alice.delete(&path).await.ok();
    alice.get(&path).await.refused(404);
}

#[tokio::test]
async fn sharing_gives_what_it_says_and_stops_at_once() {
    let (app, mut admin, mut alice, mut bob) = ready().await;
    let (path, item) = project(&mut alice).await;

    share(
        &mut alice,
        &path,
        Value::Null,
        json!([{ "username": "BOB", "role": "use" }]),
    )
    .await;
    let seen = bob.get(PROJECTS).await.ok();
    assert_eq!(
        (&seen[0]["role"], &seen[0]["owner"]),
        (&json!("use"), &json!("alice"))
    );
    let reader = [200, 200, 200, 200, 200, 200, 403, 403, 403, 403, 403];
    assert_all(&try_everything(&mut bob, &path, &item).await, &reader);
    assert_eq!(
        alice.get(&path).await.ok()["starred"],
        false,
        "stars are personal"
    );

    // The item of another project, through a project one may use.
    let (_, hidden) = project(&mut alice).await;
    let through = format!("{path}/items/{}", hidden.rsplit('/').next().unwrap());
    bob.get(&through).await.refused(404);

    // Shared with everyone, the better right wins.
    share(
        &mut alice,
        &path,
        json!("edit"),
        json!([{ "username": "bob", "role": "use" }]),
    )
    .await;
    let edited = bob
        .patch(&path, json!({ "instructions": "Be brief" }))
        .await
        .ok();
    assert_eq!(edited["role"], "edit");
    bob.delete(&path).await.refused(403);
    let mut carol = app.user(&mut admin, "carol").await;
    assert_eq!(carol.get(&path).await.ok()["instructions"], "Be brief");
    assert_eq!(admin.get(&path).await.ok()["role"], "edit");

    // The administrator closes what is shared, the owner keeps the project.
    admin.post(POLICY, json!({ "sharing": false })).await.ok();
    assert_all(&try_everything(&mut bob, &path, &item).await, &[404; 11]);
    assert_eq!(alice.get(&path).await.ok()["shared"], false);
    let members = format!("{path}/members");
    let body = json!({ "everyone": "use", "members": [] });
    let refused = alice.send(Method::PUT, &members, Some(body)).await;
    assert_eq!(refused.refused(403), "sharing_off");
    admin.post(POLICY, json!({ "sharing": true })).await.ok();
    bob.get(&path).await.ok();

    // Taken back.
    share(&mut alice, &path, Value::Null, json!([])).await;
    assert_all(&try_everything(&mut bob, &path, &item).await, &[404; 11]);
    alice.get(&item).await.ok();

    for (body, code) in [
        (
            json!({ "members": [{ "username": "nobody", "role": "use" }] }),
            400,
        ),
        (
            json!({ "members": [{ "username": "bob", "role": "owner" }] }),
            422,
        ),
        (json!({ "everyone": "owner" }), 422),
    ] {
        alice
            .send(Method::PUT, &members, Some(body))
            .await
            .refused(code);
    }
    // The owner cannot lower their own rights.
    share(
        &mut alice,
        &path,
        Value::Null,
        json!([{ "username": "alice", "role": "use" }]),
    )
    .await;
    assert_eq!(alice.get(&path).await.ok()["role"], "owner");
    admin
        .post(POLICY, json!({ "knowledge_tokens": 10 }))
        .await
        .refused(400);
}

#[tokio::test]
async fn conversations_move_in_and_out_and_stay_private() {
    let (_app, _admin, mut alice, mut bob) = ready().await;
    let (path, _) = project(&mut alice).await;
    let id: i64 = path.rsplit('/').next().unwrap().parse().unwrap();
    let chats = format!("{path}/chats");
    share(&mut alice, &path, json!("use"), json!([])).await;

    let inside = json!({ "project_id": id, "title": "Chez Zoé Lebrun" });
    let chat = alice.post("/api/conversations", inside).await.ok();
    assert_eq!(chat["project_id"], id);
    let own = bob.post("/api/conversations", json!({})).await.ok()["id"].clone();
    let own_path = format!("/api/conversations/{own}");
    assert_eq!(
        bob.get(&chats).await.ok(),
        json!([]),
        "chats of others are private"
    );
    bob.patch(&own_path, json!({ "project_id": id })).await.ok();
    assert_eq!(bob.get(&chats).await.ok()[0]["id"], own);
    assert_eq!(alice.get(&chats).await.ok().as_array().unwrap().len(), 1);
    // Another change leaves it there.
    bob.patch(&own_path, json!({ "favorite": true })).await.ok();
    assert_eq!(
        bob.get("/api/conversations").await.ok()[0]["project_id"],
        id
    );
    bob.patch(&own_path, json!({ "project_id": null }))
        .await
        .ok();
    assert_eq!(bob.get(&chats).await.ok(), json!([]));

    share(&mut alice, &path, Value::Null, json!([])).await;
    bob.patch(&own_path, json!({ "project_id": id }))
        .await
        .refused(404);
    let inside = json!({ "project_id": id });
    bob.post("/api/conversations", inside).await.refused(404);

    // The conversation outlives the project.
    alice.delete(&path).await.ok();
    let left = alice.get("/api/conversations").await.ok();
    assert_eq!(left[0]["title"], "Chez Zoé Lebrun");
    assert_eq!(left[0]["project_id"], Value::Null);
}

fn files(directory: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.push((path.display().to_string(), std::fs::read(&path).unwrap()));
        }
    }
}

#[tokio::test]
async fn nothing_typed_in_a_project_is_readable_on_disk() {
    let (app, mut admin, mut alice, _bob) = ready().await;
    // Small enough a limit for the search to run.
    admin
        .post(POLICY, json!({ "knowledge_tokens": 1000 }))
        .await
        .ok();
    let form = json!({
        "name": "Operation Perenelle", "description": "Descriptif Perenelle",
        "instructions": "Consignes Perenelle",
    });
    let id = alice.post(PROJECTS, form).await.ok()["id"].clone();
    let items = format!("{PROJECTS}/{id}/items");
    let content = "Le dossier Perenelle concerne Zoé Lebrun.\n\n".repeat(200);
    let item = json!({ "name": "Fiche Perenelle", "content": content });
    alice.post(&items, item).await.ok();
    let chat = alice
        .post("/api/conversations", json!({ "project_id": id }))
        .await
        .ok();
    let messages = format!("/api/conversations/{}/messages", chat["id"]);
    let question = json!({ "content": "Que dit le dossier ?" });
    let answer = alice.post(&messages, question).await.ok();
    assert_eq!(answer["knowledge"]["mode"], "extracts");

    let mut found = Vec::new();
    files(app.dir.path(), &mut found);
    assert!(
        found.iter().any(|(name, _)| name.ends_with("-wal")),
        "the journal is checked too"
    );
    for (name, bytes) in &found {
        for word in ["erenelle", "Lebrun", "onsignes", "escriptif", "Le dossier"] {
            let seen = bytes
                .windows(word.len())
                .any(|part| part == word.as_bytes());
            assert!(!seen, "{word} is readable in {name}");
        }
    }
    // Nor in the reports of the administrator.
    for report in ["/api/admin/audit-log", "/api/admin/activity"] {
        let answer = admin.get(report).await;
        assert!(answer.status.is_success(), "{report}");
        let text = answer.text();
        assert!(
            !text.contains("erenelle") && !text.contains("Lebrun"),
            "{report}"
        );
    }
}
