//! Sign-in, sessions and user management.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{App, PASSWORD};
use serde_json::json;
use tv_server::ImposedSettings;

#[tokio::test]
async fn cookie_is_protected() {
    // The proxy is named: a private address is not one by itself.
    let app = App::with(ImposedSettings {
        trusted_proxies: Some(vec!["172.17.0.1/32".parse().unwrap()]),
        ..ImposedSettings::default()
    });
    let _ = app.admin().await;
    let mut client = app.visitor();
    let answer = client.sign_in("ROOT").await;
    let cookie = answer.headers["set-cookie"].to_str().unwrap().to_owned();
    assert!(cookie.contains("; HttpOnly; SameSite=Lax"), "{cookie}");
    assert!(!cookie.contains("Secure"), "plain HTTP: {cookie}");
    assert_eq!(answer.ok(), json!({ "username": "root" }));

    // Behind a proxy that terminates TLS.
    let mut client = app.visitor().header("x-forwarded-proto", "https");
    client.address = "172.17.0.1:1000".parse().unwrap();
    let answer = client.sign_in("root").await;
    assert!(answer.headers.contains_key("strict-transport-security"));
    let cookie = answer.headers["set-cookie"].to_str().unwrap();
    assert!(cookie.ends_with("; Secure"), "{cookie}");

    // The same header from an unknown address proves nothing.
    let mut client = app.visitor().header("x-forwarded-proto", "https");
    let answer = client.sign_in("root").await;
    assert!(!answer.headers.contains_key("strict-transport-security"));
}

#[tokio::test]
async fn signing_out_closes_the_session_on_the_server() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut stolen = admin.clone();
    stolen.get("/api/account").await.ok();
    admin.post("/api/logout", json!({})).await.ok();
    assert_eq!(admin.cookie, None);
    assert_eq!(
        stolen.get("/api/account").await.refused(401),
        "unauthorized"
    );
}

#[tokio::test]
async fn guessing_is_throttled_per_account_then_per_address() {
    let app = App::new();
    let mut admin = app.admin().await;
    app.user(&mut admin, "alice").await;
    let mut attacker = app.visitor();
    let guess = |name: &str| json!({ "username": name, "password": "wrong" });
    for name in ["alice", "ALICE", " alice ", "alice", "Alice"] {
        let answer = attacker.post("/api/login", guess(name)).await;
        assert_eq!(answer.refused(401), "wrong_credentials");
    }
    // Even with the right password, and from another address.
    let mut other = app.visitor();
    other.address = "203.0.113.9:1".parse().unwrap();
    assert_eq!(
        other.sign_in("alice").await.refused(429),
        "too_many_requests"
    );

    for i in 0..14 {
        let answer = attacker.post("/api/login", guess(&format!("u{i}"))).await;
        assert_eq!(answer.refused(401), "wrong_credentials");
    }
    let answer = attacker.post("/api/login", guess("new")).await;
    assert_eq!(answer.refused(429), "too_many_requests");
    other.sign_in("root").await.ok();
}

#[tokio::test]
async fn pages_of_other_sites_cannot_act() {
    let app = App::new();
    let admin = app.admin().await;
    let body = || json!({ "username": "evil", "password": PASSWORD });
    for (name, value) in [
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "same-site"),
        ("origin", "https://evil.example"),
        ("origin", "null"),
    ] {
        let mut client = admin.clone().header(name, value);
        let answer = client.post("/api/admin/users", body()).await;
        assert_eq!(answer.refused(403), "cross_site", "{name}: {value}");
        // Sign-in too: a page must not sign a visitor into its own account.
        let mut client = app.visitor().header(name, value);
        assert_eq!(client.sign_in("root").await.refused(403), "cross_site");
    }
    let mut client = admin
        .header("host", "veil.example")
        .header("origin", "https://veil.example");
    client.post("/api/admin/users", body()).await.ok();
}

#[tokio::test]
async fn administrators_manage_users() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    for path in ["/api/admin/users", "/api/admin/health"] {
        assert_eq!(alice.get(path).await.refused(403), "admin_only");
    }
    let body = json!({ "username": "Alice", "password": PASSWORD });
    let answer = admin.post("/api/admin/users", body).await;
    assert_eq!(answer.refused(409), "username_taken");
    let body = json!({ "username": "bob", "password": "short" });
    let answer = admin.post("/api/admin/users", body).await;
    assert_eq!(answer.refused(400), "weak_password");

    // A new role applies to open sessions.
    let role = |role: &str| json!({ "role": role });
    admin
        .patch("/api/admin/users/alice/role", role("admin"))
        .await
        .ok();
    let users = alice.get("/api/admin/users").await.ok();
    assert_eq!(users.as_array().unwrap().len(), 2);
    admin
        .patch("/api/admin/users/alice/role", role("user"))
        .await
        .ok();
    alice.get("/api/admin/users").await.refused(403);

    for name in ["root", "ROOT"] {
        let path = format!("/api/admin/users/{name}");
        assert_eq!(admin.delete(&path).await.refused(400), "own_account");
        let path = format!("{path}/role");
        assert_eq!(
            admin.patch(&path, role("user")).await.refused(400),
            "own_account"
        );
    }

    let body = json!({ "password": "a-new-pass-for-alice" });
    admin
        .post("/api/admin/users/alice/password", body)
        .await
        .ok();
    alice.get("/api/account").await.refused(401);
    admin.delete("/api/admin/users/alice").await.ok();
    assert_eq!(
        app.visitor().sign_in("alice").await.refused(401),
        "wrong_credentials"
    );
}

#[tokio::test]
async fn errors_have_one_format() {
    let app = App::new();
    let mut client = app.visitor();
    let answer = client.get("/api/nothing").await;
    assert_eq!(answer.json()["detail"], "Not Found");
    assert_eq!(answer.headers["x-content-type-options"], "nosniff");
    assert_eq!(answer.refused(404), "not_found");
    assert_eq!(
        client.get("/api/login").await.refused(405),
        "method_not_allowed"
    );
    let answer = client.post("/api/login", json!({ "username": 1 })).await;
    assert_eq!(answer.json()["detail"][0]["loc"], json!(["body"]));
    assert_eq!(answer.refused(422), "invalid_body");
}

/// Who, what and why, latest first.
async fn log(admin: &mut common::Client, event: &str) -> Vec<[String; 2]> {
    let path = format!("/api/admin/audit-log?event={event}");
    let entries = admin.get(&path).await.ok();
    let text = |entry: &serde_json::Value, field: &str| {
        entry[field].as_str().unwrap_or_default().to_owned()
    };
    let entries = entries.as_array().unwrap().iter();
    entries
        .map(|entry| [text(entry, "username"), text(entry, "target")])
        .collect()
}

#[tokio::test]
async fn refused_sign_ins_and_changes_of_accounts_are_recorded() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let pair = |who: &str, what: &str| [who.to_owned(), what.to_owned()];

    // The second name is a password typed in the wrong field.
    let mut visitor = app.visitor();
    for name in ["ALICE", "hunter2-fictitious"] {
        let guess = json!({ "username": name, "password": "wrong" });
        visitor.post("/api/login", guess).await.refused(401);
    }
    assert_eq!(
        log(&mut admin, "session.open.refused").await,
        [
            pair("", "wrong_credentials"),
            pair("alice", "wrong_credentials")
        ]
    );
    let all = admin.get("/api/admin/audit-log?event=all").await.text();
    assert!(!all.contains("hunter2"));

    let twice = json!({ "username": "Alice", "password": PASSWORD });
    admin.post("/api/admin/users", twice).await.refused(409);
    for (name, status) in [("alice", 200), ("nobody", 404)] {
        let path = format!("/api/admin/users/{name}/role");
        let answer = admin.patch(&path, json!({ "role": "admin" })).await;
        assert_eq!(answer.status, status);
    }
    let guess = json!({ "current_password": "wrong", "new_password": PASSWORD });
    alice
        .post("/api/account/password", guess)
        .await
        .refused(400);
    for (event, expected) in [
        ("user.create", pair("root", "alice (user)")),
        ("user.create.refused", pair("root", "Alice (user)")),
        ("user.role", pair("root", "alice (admin)")),
        ("user.role.refused", pair("root", "nobody (admin)")),
        ("user.password.refused", pair("alice", "")),
    ] {
        assert_eq!(log(&mut admin, event).await, [expected], "{event}");
    }
}

#[tokio::test]
async fn the_pages_are_told_what_the_server_offers() {
    let app = App::new();
    let mut admin = app.admin().await;
    let offered = admin.get("/api/features").await.ok();
    // Without the reader of files.
    for files in ["chat_files", "project_files", "share_files"] {
        assert_eq!(offered[files], false, "{files}");
    }
    assert_eq!(offered.get("file_jobs"), None);
    assert_eq!(admin.get("/api/file-anon/jobs").await.status, 404);
    let path = "/api/features";
    assert_eq!(app.visitor().get(path).await.refused(401), "unauthorized");
}

/// Another person may get the user name of somebody who left. What an editor
/// masked is kept under that name: it must go with the account.
#[tokio::test]
async fn a_new_account_does_not_read_the_mappings_of_the_one_it_replaces() {
    let app = App::new();
    let mut admin = app.admin().await;
    let form = json!({
        "provider": "anthropic", "name": "Contract", "credentials": { "api_key": "good" },
    });
    admin.post("/api/admin/connections", form).await.ok();
    let said = |content: &str| {
        json!({
            "messages": [{ "role": "user", "content": content }],
            "conversation_id": "main",
        })
    };

    let mut carol = app.user(&mut admin, "carol").await;
    let mut editor = carol.program().await;
    let first = said("I am Max Morel");
    editor.post("/api/extension/chat", first).await.ok();
    // The model writes the token, and the one who gave the name reads it.
    let asked = editor.post("/api/extension/chat", said("[[PERSON_1]]"));
    let answer = asked.await.ok();
    assert!(answer.to_string().contains("Max Morel"), "{answer}");

    admin.delete("/api/admin/users/carol").await.ok();
    let mut other = app.user(&mut admin, "Carol").await;
    let mut editor = other.program().await;
    let asked = editor.post("/api/extension/chat", said("[[PERSON_1]]"));
    let answer = asked.await.ok();
    assert!(!answer.to_string().contains("Morel"), "{answer}");
}
