//! Installation: first administrator, resumable wizard, diagnosis.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use common::{options, App, PASSWORD};
use serde_json::{json, Value};
use tv_server::{FirstAdmin, ImposedSettings, Secret, ServerState};

fn claim(code: &str, username: &str) -> Value {
    json!({ "code": code, "username": username, "password": PASSWORD })
}

#[tokio::test]
async fn first_visit_creates_the_administrator_then_resumes() {
    let app = App::new();
    let code = app.state.setup_code().unwrap();
    let mut client = app.visitor();
    let status = client.get("/api/setup/status").await.ok();
    assert_eq!(status, json!({ "needed": true, "step": "admin" }));

    let wrong = client.post("/api/setup/admin", claim("0000", "root")).await;
    assert_eq!(wrong.refused(403), "wrong_setup_code");
    client
        .post("/api/setup/admin", claim(&code.to_lowercase(), "root"))
        .await
        .ok();
    assert_eq!(client.get("/api/account").await.ok()["role"], "admin");
    assert_eq!(app.state.setup_code(), None);

    // Leaving halfway, even through a restart, resumes at the same step.
    client
        .post("/api/setup/step", json!({ "step": "signin" }))
        .await
        .ok();
    let dir = Arc::clone(&app.dir);
    drop((app, client));
    let app = App::start(dir, ImposedSettings::default());
    assert_eq!(app.state.setup_code(), None);
    let mut client = app.visitor();
    let status = client.get("/api/setup/status").await.ok();
    assert_eq!(status, json!({ "needed": true, "step": "signin" }));
    assert!(
        client
            .post("/api/setup/complete", json!({}))
            .await
            .refused(401)
            == "unauthorized"
    );
    client.sign_in("root").await.ok();
    client.post("/api/setup/complete", json!({})).await.ok();
    let status = client.get("/api/setup/status").await.ok();
    assert_eq!(status, json!({ "needed": false, "step": null }));

    let late = client.post("/api/setup/admin", claim(&code, "other")).await;
    assert_eq!(late.refused(409), "setup_done");
}

#[tokio::test]
async fn simultaneous_claims_give_one_administrator() {
    let app = App::new();
    let code = app.state.setup_code().unwrap();
    let claims = (0..6).map(|i| {
        let (mut client, body) = (app.visitor(), claim(&code, &format!("admin{i}")));
        tokio::spawn(async move { client.post("/api/setup/admin", body).await.status.as_u16() })
    });
    let claims: Vec<_> = claims.collect();
    let mut statuses = Vec::new();
    for claim in claims {
        statuses.push(claim.await.unwrap());
    }
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409, 409, 409, 409, 409]);
}

#[tokio::test]
async fn guessing_the_code_is_throttled() {
    let app = App::new();
    let mut client = app.visitor();
    for _ in 0..10 {
        let answer = client.post("/api/setup/admin", claim("X", "root")).await;
        assert_eq!(answer.refused(403), "wrong_setup_code");
    }
    let code = app.state.setup_code().unwrap();
    let blocked = client.post("/api/setup/admin", claim(&code, "root")).await;
    assert!(blocked.headers.contains_key("retry-after"));
    assert_eq!(blocked.refused(429), "too_many_requests");
}

#[tokio::test]
async fn imposed_administrator_skips_the_wizard() {
    let imposed = || ImposedSettings {
        first_admin: Some(FirstAdmin {
            username: "ops".into(),
            password: Secret::new(PASSWORD),
        }),
        ..ImposedSettings::default()
    };
    let app = App::with(imposed());
    assert_eq!(app.state.setup_code(), None);
    let mut client = app.visitor();
    assert_eq!(client.get("/api/setup/status").await.ok()["needed"], false);
    client.sign_in("ops").await.ok();

    // The imposed password is for the first start only.
    let body = json!({ "current_password": PASSWORD, "new_password": "another-pass-12" });
    client.post("/api/account/password", body).await.ok();
    let dir = Arc::clone(&app.dir);
    drop((app, client));
    let app = App::start(dir, imposed());
    assert_eq!(
        app.visitor().sign_in("ops").await.refused(401),
        "wrong_credentials"
    );
}

#[tokio::test]
async fn weak_imposed_password_is_refused_without_printing_it() {
    let dir = tempfile::tempdir().unwrap();
    let imposed = ImposedSettings {
        first_admin: Some(FirstAdmin {
            username: "ops".into(),
            password: Secret::new("short"),
        }),
        ..ImposedSettings::default()
    };
    assert!(!format!("{imposed:?}").contains("short"));
    let error = ServerState::open(options(dir.path(), imposed))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("at least 12 characters"), "{error}");
}

#[tokio::test]
async fn diagnosis_is_the_same_beside_a_running_server() {
    let app = App::new();
    let mut admin = app.admin().await;
    let page = admin.get("/api/admin/health").await.ok();
    let state = |page: &Value, id: &str| {
        let checks = page.as_array().unwrap();
        let check = checks.iter().find(|check| check["id"] == id).unwrap();
        check["state"].as_str().unwrap().to_owned()
    };
    assert_eq!(state(&page, "database"), "ok");
    assert_eq!(state(&page, "detection"), "ok");
    assert_eq!(state(&page, "setup"), "ok");
    assert_eq!(state(&page, "https"), "warning");
    assert_eq!(state(&page, "backup"), "warning");

    let options = options(app.dir.path(), ImposedSettings::default());
    let doctor = ServerState::inspect(options).unwrap();
    let doctor = serde_json::to_value(doctor.health().await).unwrap();
    for id in ["database", "detection", "setup", "master_key", "backup"] {
        assert_eq!(state(&doctor, id), state(&page, id), "{id}");
    }
}

#[tokio::test]
async fn probes_answer_without_a_session() {
    let app = App::new();
    let mut client = app.visitor();
    assert_eq!(client.get("/healthz").await.ok(), json!({ "status": "ok" }));
    client.get("/readyz").await.ok();
}
