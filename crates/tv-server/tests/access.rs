//! Who may call what: every route for every kind of visitor, then the rules on
//! company connections and personal accounts.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::http::Method;
use common::{App, Client};
use serde_json::{json, Value};
use tv_core::{Credential, CredentialRequest, Refusal, UpstreamAuth, UpstreamCredentials};
use tv_server::{route_list, Access, ImposedSettings, Secret};

const CONNECTIONS: &str = "/api/admin/connections";
const POLICY: &str = "/api/admin/connection-policy";
const SECRET: &str = "company-fictitious-key";

async fn connect(admin: &mut Client, provider: &str, groups: Value) -> String {
    let form = json!({
        "provider": provider, "name": format!("Contract {provider}"), "groups": groups,
        "credentials": { "api_key": SECRET },
    });
    let answer = admin.post(CONNECTIONS, form).await.ok();
    format!("{CONNECTIONS}/{}", answer["id"].as_i64().unwrap())
}

async fn allow_personal(admin: &mut Client, provider: &str, enabled: bool, groups: Value) {
    let rule = json!({ "provider": provider, "enabled": enabled, "groups": groups });
    admin
        .post(POLICY, json!({ "personal": [rule], "stored": "keep" }))
        .await
        .ok();
}

async fn chat(user: &mut Client, body: Value) -> common::Answer {
    let id = user.post("/api/conversations", json!({})).await.ok()["id"].clone();
    user.post(&format!("/api/conversations/{id}/messages"), body)
        .await
}

#[tokio::test]
async fn every_route_is_closed_to_who_has_no_right() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut user = app.user(&mut admin, "alice").await;
    let routes = route_list();
    assert!(routes.len() > 60);
    for (method, path, access) in routes {
        let path = path.replace("{id}", "1").replace("{provider}", "claude");
        let body = (method != Method::GET).then(|| json!({}));
        let name = format!("{method} {path}");
        let mut visitor = app.visitor();
        let anonymous = visitor.send(method.clone(), &path, body.clone()).await;
        match access {
            Access::Public => assert_ne!(anonymous.status, 403, "{name}"),
            _ => assert_eq!(anonymous.status, 401, "{name}"),
        }
        // A browser session is not an API key.
        let expected = match access {
            Access::Admin => 403,
            Access::ApiKey | Access::Gateway => 401,
            Access::Public | Access::User => continue,
        };
        let refused = user.send(method, &path, body).await;
        assert_eq!(refused.status, expected, "{name}");
    }
}

#[tokio::test]
async fn personal_accounts_follow_the_policy() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let link = "/api/account/openai/link";
    let key = json!({ "api_key": "alice-fictitious-key" });
    let own = json!({ "content": "hello", "source": "personal", "provider": "openai" });

    // Off by default, on for others, on for another provider.
    alice.post(link, key.clone()).await.refused(403);
    allow_personal(&mut admin, "openai", true, json!(["role:admin"])).await;
    alice.post(link, key.clone()).await.refused(403);
    allow_personal(&mut admin, "claude", true, json!([])).await;
    alice.post(link, key.clone()).await.refused(403);

    allow_personal(&mut admin, "openai", true, json!(["role:user"])).await;
    alice.post(link, key).await.ok();
    let id = alice.post("/api/conversations", json!({})).await.ok()["id"].clone();
    let messages = format!("/api/conversations/{id}/messages");
    alice.post(&messages, own.clone()).await.ok();
    assert_eq!(app.ai.last().key, "alice-fictitious-key");

    // Switched off in the middle of a conversation: nothing more is sent.
    allow_personal(&mut admin, "openai", false, json!([])).await;
    let sent = app.ai.seen().len();
    for body in [own, json!({ "content": "hello" })] {
        let answer = alice.post(&messages, body).await;
        assert!(answer.status.is_client_error(), "{}", answer.text());
    }
    assert_eq!(app.ai.seen().len(), sent);
}

#[tokio::test]
async fn company_connections_stay_in_their_groups_and_keep_their_key() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let one = connect(&mut admin, "claude", json!(["role:admin"])).await;
    let hello = json!({ "content": "hello" });
    assert!(chat(&mut alice, hello.clone())
        .await
        .status
        .is_client_error());
    assert!(app.ai.seen().is_empty());
    admin.patch(&one, json!({ "groups": [] })).await.ok();
    chat(&mut alice, hello.clone()).await.ok();
    assert_eq!(app.ai.last().key, SECRET);

    let tested = admin.post(&format!("{one}/test"), json!({})).await.ok();
    assert_eq!(tested["ok"], true);
    // The key is never shown again, not even to an administrator.
    for path in [
        CONNECTIONS,
        POLICY,
        "/api/admin/usage",
        "/api/admin/audit-log",
    ] {
        let answer = admin.get(path).await;
        assert!(!answer.text().contains(SECRET), "{path}");
        alice.get(path).await.refused(403);
    }
    for path in ["/api/account", "/api/models"] {
        assert!(!alice.get(path).await.text().contains(SECRET), "{path}");
    }
    let usage = admin.get("/api/admin/usage").await.ok();
    assert_eq!(usage[0]["requests"], 1);
    assert_eq!(usage[0]["input_tokens"], 10);
    let csv = admin.get("/api/admin/usage.csv").await;
    assert!(csv.status.is_success() && csv.text().lines().count() >= 2);

    admin.delete(&one).await.ok();
    admin.delete(&one).await.refused(404);
    assert!(chat(&mut alice, hello).await.status.is_client_error());
}

#[tokio::test]
async fn gateway_modes_say_what_is_open_and_why_the_rest_is_not() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let key = alice
        .post("/api/keys", json!({ "label": "cli" }))
        .await
        .ok();
    let mut agent = app
        .visitor()
        .header("x-tokenveil-key", key["key"].as_str().unwrap());
    let modes = agent.get("/gateway/modes").await.ok();
    assert_eq!(
        (&modes["anthropic"], &modes["openai"]),
        (&json!([]), &json!([]))
    );
    assert!(modes["refused"]["anthropic"]["company"]["code"].is_string());

    connect(&mut admin, "claude", json!([])).await;
    allow_personal(&mut admin, "openai", true, json!([])).await;
    let modes = agent.get("/gateway/modes").await;
    assert!(!modes.text().contains(SECRET));
    let modes = modes.ok();
    assert_eq!(modes["anthropic"], json!(["company"]));
    assert_eq!(modes["openai"], json!(["personal"]));
    assert_eq!(modes["connections"]["anthropic"], "Contract claude");
    app.visitor()
        .header("x-tokenveil-key", "tv-unknown")
        .get("/gateway/modes")
        .await
        .refused(401);
}

/// Asks from where the gateway does: a thread that may block.
async fn resolve(app: &App, own: bool) -> Credential {
    let state = app.state.clone();
    tokio::task::spawn_blocking(move || {
        state.resolve(&CredentialRequest {
            user: "alice",
            provider: "openai",
            model: None,
            client_sent_own: own,
        })
    })
    .await
    .unwrap()
    .unwrap()
}

#[tokio::test]
async fn the_gateway_gets_the_credential_of_the_connection_or_a_refusal() {
    let app = App::new();
    let mut admin = app.admin().await;
    app.user(&mut admin, "alice").await;
    let refused = |credential| match credential {
        Credential::Refused(reason) => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused(resolve(&app, false).await), Refusal::NoConnection);
    assert_eq!(
        refused(resolve(&app, true).await),
        Refusal::PersonalAccountsOff
    );
    let one = connect(&mut admin, "openai", json!([])).await;
    let Credential::Company(company) = resolve(&app, false).await else {
        panic!("the company connection was expected");
    };
    assert!(company.base_url.unwrap().starts_with("http://127.0.0.1"));
    assert!(matches!(company.auth, UpstreamAuth::Bearer(key) if key.expose() == SECRET));

    // Changes apply to the next request of a session that is already open.
    allow_personal(&mut admin, "openai", true, json!([])).await;
    assert!(matches!(
        resolve(&app, true).await,
        Credential::Personal(None)
    ));
    allow_personal(&mut admin, "openai", false, json!([])).await;
    assert_eq!(
        refused(resolve(&app, true).await),
        Refusal::PersonalAccountsOff
    );
    admin
        .patch(&one, json!({ "groups": ["role:admin"] }))
        .await
        .ok();
    assert_eq!(refused(resolve(&app, false).await), Refusal::NotAllowed);
}

#[tokio::test]
async fn imposed_settings_cannot_be_changed() {
    let account = json!({ "provider": "claude", "api_key": SECRET, "name": "Imposed" });
    let app = App::with(ImposedSettings {
        company_connection: Some(Secret::new(account.to_string())),
        personal_accounts: Some(Vec::new()),
        ..ImposedSettings::default()
    });
    let mut admin = app.admin().await;
    let shown = admin.get(CONNECTIONS).await.ok();
    assert_eq!(shown[0]["locked"], true);
    let one = format!("{CONNECTIONS}/{}", shown[0]["id"].as_i64().unwrap());
    let renamed = admin.patch(&one, json!({ "name": "Mine" })).await;
    assert_eq!(renamed.refused(409), "locked");
    assert_eq!(admin.delete(&one).await.refused(409), "locked");
    let rule = json!({ "provider": "openai", "enabled": true, "groups": [] });
    let policy = json!({ "personal": [rule], "stored": "keep" });
    assert_eq!(admin.post(POLICY, policy).await.refused(409), "locked");
}

#[tokio::test]
async fn a_new_key_is_tried_at_once_and_kept_when_refused() {
    let app = App::new();
    let mut admin = app.admin().await;
    let form = |key: &str| {
        json!({
            "provider": "openai", "name": "Contract", "credentials": { "api_key": key },
        })
    };
    let answer = admin.post(CONNECTIONS, form("revoked-key")).await.ok();
    assert_eq!(answer["test"]["ok"], false);
    assert_eq!(answer["test"]["code"], "invalid_credentials");
    assert_eq!(answer["state"], "revoked");
    let shown = admin.get(CONNECTIONS).await.ok();
    assert_eq!(shown[0]["id"], answer["id"]);
    assert!(shown[0]["id"].is_i64());

    let one = format!("{CONNECTIONS}/{}", answer["id"]);
    let renamed = admin.patch(&one, json!({ "name": "Other" })).await.ok();
    assert_eq!(renamed["test"], Value::Null);
    let right = json!({ "credentials": { "api_key": SECRET } });
    let answer = admin.patch(&one, right).await.ok();
    assert_eq!(answer["test"], json!({ "ok": true }));
    assert_eq!(answer["state"], "ok");
}
