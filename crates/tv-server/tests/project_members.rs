//! Who leaves, who owns, and what the activity log says about it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::http::Method;
use common::{App, Client};
use serde_json::{json, Value};

const NAME: &str = "Dossier Perenelle";

struct Ready {
    app: App,
    admin: Client,
    alice: Client,
    bob: Client,
    /// A project of Alice with one item, shared with Bob.
    path: String,
    id: i64,
}

async fn ready() -> Ready {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let bob = app.user(&mut admin, "bob").await;
    let form = json!({ "name": NAME, "instructions": "Help Zoé Lebrun" });
    let id = alice.post("/api/projects", form).await.ok()["id"]
        .as_i64()
        .unwrap();
    let path = format!("/api/projects/{id}");
    let item = json!({ "name": "notes", "content": "Max Morel likes tea" });
    alice.post(&format!("{path}/items"), item).await.ok();
    share(&mut alice, &path, &["bob"]).await.ok();
    Ready {
        app,
        admin,
        alice,
        bob,
        path,
        id,
    }
}

async fn put(user: &mut Client, path: &str, body: Value) -> common::Answer {
    user.send(Method::PUT, path, Some(body)).await
}

async fn share(user: &mut Client, path: &str, names: &[&str]) -> common::Answer {
    let members: Vec<Value> = names
        .iter()
        .map(|name| json!({ "username": name, "role": "use" }))
        .collect();
    put(
        user,
        &format!("{path}/members"),
        json!({ "members": members }),
    )
    .await
}

/// Latest events first, with the name of who did them and their target.
async fn log(admin: &mut Client, event: &str) -> Vec<[String; 2]> {
    let path = format!("/api/admin/audit-log?event={event}");
    let entries = admin.get(&path).await.ok();
    let text = |entry: &Value, field: &str| entry[field].as_str().unwrap_or("").to_owned();
    entries
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| [text(entry, "username"), text(entry, "target")])
        .collect()
}

#[tokio::test]
async fn trying_names_is_slow_and_leaves_a_trace() {
    let Ready {
        mut admin,
        mut alice,
        mut bob,
        path,
        id,
        ..
    } = ready().await;
    let mut tries = 0;
    let refused = loop {
        // A right name in between does not start the count again.
        if tries == 7 {
            share(&mut alice, &path, &["bob", "root"]).await.ok();
        }
        let answer = share(&mut alice, &path, &["bob", "nobody"]).await;
        if answer.status != 400 {
            break answer;
        }
        assert_eq!(answer.refused(400), "unknown_user");
        tries += 1;
    };
    assert_eq!(tries, 20);
    assert!(refused.headers.contains_key("retry-after"));
    assert_eq!(refused.refused(429), "too_many_requests");
    // The same count for the other way to ask.
    let owner = format!("{path}/owner");
    put(&mut alice, &owner, json!({ "username": "bob" }))
        .await
        .refused(429);
    // Closing a project never waits, and another user is not concerned.
    share(&mut alice, &path, &["bob"]).await.ok();
    share(&mut alice, &path, &[]).await.ok();
    let other = bob.post("/api/projects", json!({ "name": "x" })).await.ok();
    let other = format!("/api/projects/{}", other["id"]);
    share(&mut bob, &other, &["nobody"]).await.refused(400);

    let target = format!("project {id}");
    let mine = |entries: Vec<[String; 2]>| {
        let mine = [String::from("alice"), target.clone()];
        entries.into_iter().filter(|entry| *entry == mine).count()
    };
    assert_eq!(mine(log(&mut admin, "project.share.refused").await), 20);
    // ready, root, then the two that close.
    assert_eq!(mine(log(&mut admin, "project.share").await), 4);
}

#[tokio::test]
async fn what_was_refused_is_not_recorded_as_done() {
    let Ready {
        mut admin,
        mut bob,
        path,
        ..
    } = ready().await;
    bob.delete(&path).await.refused(403);
    admin.delete(&path).await.refused(404);
    admin.delete("/api/keys/999").await.refused(404);
    for event in ["project.delete", "key.delete"] {
        assert_eq!(log(&mut admin, event).await.len(), 0, "{event}");
    }
    assert_eq!(log(&mut admin, "project.delete.refused").await.len(), 2);
    assert_eq!(log(&mut admin, "key.delete.refused").await.len(), 1);
}

#[tokio::test]
async fn a_member_leaves_and_the_owner_stays() {
    let Ready {
        mut alice,
        mut bob,
        path,
        ..
    } = ready().await;
    let leave = format!("{path}/leave");
    let refused = alice.post(&leave, json!({})).await;
    assert_eq!(refused.refused(409), "owner_cannot_leave");

    let open = json!({ "everyone": "use", "members": [{ "username": "bob", "role": "edit" }] });
    put(&mut alice, &format!("{path}/members"), open).await.ok();
    let refused = bob.post(&leave, json!({})).await;
    assert_eq!(refused.refused(409), "shared_with_everyone");
    assert_eq!(bob.get(&path).await.ok()["role"], "edit", "nothing changed");

    share(&mut alice, &path, &["bob"]).await.ok();
    bob.post(&leave, json!({})).await.ok();
    bob.get(&path).await.refused(404);
    bob.post(&leave, json!({})).await.refused(404);
    let left = alice.get(&format!("{path}/members")).await.ok();
    assert_eq!(left["members"], json!([]));
}

#[tokio::test]
async fn a_shared_project_outlives_the_account_of_its_owner() {
    let Ready {
        app,
        mut admin,
        mut alice,
        mut bob,
        path,
        id,
    } = ready().await;
    let chat = bob
        .post("/api/conversations", json!({ "project_id": id }))
        .await
        .ok();
    let account = "/api/admin/users/alice";
    let refused = admin.delete(account).await;
    assert_eq!(refused.json()["projects"], 1);
    assert_eq!(refused.refused(409), "shared_projects");
    assert_eq!(log(&mut admin, "user.delete.refused").await.len(), 1);
    alice.get(&path).await.ok();

    // The administrator gives it away without seeing it.
    let list = admin.get("/api/admin/projects").await;
    assert!(!list.text().contains("erenelle"), "{}", list.text());
    let list = list.ok();
    assert_eq!(
        (&list[0]["id"], &list[0]["owner"]),
        (&json!(id), &json!("alice"))
    );
    assert_eq!(
        (&list[0]["shared"], &list[0]["members"]),
        (&json!(true), &json!(1))
    );
    let owner = format!("/api/admin/projects/{id}/owner");
    let to = |name: &str| json!({ "username": name });
    put(&mut bob, &owner, to("bob")).await.refused(403);
    put(&mut admin, &owner, to("nobody")).await.refused(400);
    put(&mut admin, "/api/admin/projects/99/owner", to("bob"))
        .await
        .refused(404);
    let refused = put(&mut admin, &owner, to("Root")).await;
    assert_eq!(refused.refused(400), "own_account");
    let term = json!({ "term": "Perenelle", "label": "PROJECT", "is_regex": false });
    alice.post("/api/custom-terms", term).await.ok();
    let given = put(&mut admin, &owner, to("bob")).await;
    assert_eq!(given.ok(), json!({ "ok": true, "lost_terms": 1 }));
    admin.get(&path).await.refused(404);

    assert_eq!(bob.get(&path).await.ok()["role"], "owner");
    assert_eq!(alice.get(&path).await.ok()["role"], "edit");
    admin.delete(account).await.ok();
    assert_eq!(bob.get(&path).await.ok()["name"], NAME);
    assert_eq!(
        bob.get("/api/conversations").await.ok()[0]["project_id"],
        id
    );
    assert_eq!(
        bob.get("/api/conversations").await.ok()[0]["id"],
        chat["id"]
    );

    // A project that nobody else uses goes with the account.
    let mut carol = app.user(&mut admin, "carol").await;
    put(&mut bob, &format!("{path}/owner"), to("carol"))
        .await
        .ok();
    share(&mut carol, &path, &[]).await.ok();
    admin.delete("/api/admin/users/carol").await.ok();
    bob.get(&path).await.refused(404);
    assert_eq!(
        bob.get("/api/conversations").await.ok()[0]["project_id"],
        Value::Null
    );
}

#[tokio::test]
async fn an_item_is_edited_in_place() {
    let Ready {
        mut alice,
        mut bob,
        path,
        ..
    } = ready().await;
    let items = format!("{path}/items");
    let old = alice.get(&items).await.ok()[0].clone();
    let item = format!("{items}/{}", old["id"]);
    bob.patch(&item, json!({ "name": "x" })).await.refused(403);
    for (body, status) in [
        (json!({ "name": " " }), 400),
        (json!({ "content": " " }), 400),
        (json!({ "content": "x".repeat(2 * 1024 * 1024 + 1) }), 413),
    ] {
        alice.patch(&item, body).await.refused(status);
    }
    alice
        .patch(&format!("{items}/99"), json!({ "name": "x" }))
        .await
        .refused(404);

    let named = alice.patch(&item, json!({ "name": "New" })).await.ok();
    assert_eq!(
        (&named["name"], &named["size"]),
        (&json!("New"), &old["size"])
    );
    let text = json!({ "content": "Max Morel likes coffee" });
    let changed = alice.patch(&item, text).await.ok();
    assert_eq!(
        (&changed["id"], &changed["name"]),
        (&old["id"], &json!("New"))
    );
    assert_eq!(
        (&changed["size"], &changed["tokens"]),
        (&json!(22), &json!(8))
    );
    let read = bob.get(&item).await.ok();
    assert_eq!(read["content"], "Max Morel likes coffee");
}
