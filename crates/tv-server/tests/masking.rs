//! Custom terms, categories, preferences, API keys, public API and shares.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::App;
use serde_json::{json, Value};
use tv_core::{Admission, AdmissionLimits};

const TEXT: &str = "Zoé Lebrun wrote to alice.martin@example.com about Projet Zephyr";

/// A session of the public API is stored like a share, and a share answers to
/// whoever signs in and holds its code. A session answers to its owner only:
/// its identifier is not a secret for the programs that pass it around.
#[tokio::test]
async fn a_session_of_the_public_api_is_not_a_share_for_colleagues() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let mut bob = app.user(&mut admin, "bob").await;
    let mut program = alice.program().await;
    let translate = "/api/mapping-share/translate";

    let masked = json!({ "text": TEXT });
    let masked = program.post("/api/v1/anonymize", masked).await.ok();
    let held = json!({
        "share_code": masked["session_id"],
        "text": "<PERSON_1>, <EMAIL_ADDRESS_1>",
    });
    let answer = bob.post(translate, held.clone()).await;
    assert!(!answer.text().contains("Lebrun"), "{}", answer.text());
    answer.refused(404);
    let id = masked["session_id"].as_str().unwrap();
    let status = program.get(&format!("/api/v1/sessions/{id}")).await.ok();
    assert_eq!(status["uses"], 0);

    // Its owner restores with it wherever a code is asked.
    let restored = alice.post(translate, held).await.ok();
    assert_eq!(restored["text"], "Zoé Lebrun, alice.martin@example.com");

    // A share is still for whoever holds its code.
    let shared = json!({ "content": TEXT });
    let shared = alice.post("/api/mapping-share", shared).await.ok();
    let held = json!({ "share_code": shared["share_code"], "text": "<PERSON_1>" });
    let restored = bob.post(translate, held).await.ok();
    assert_eq!(restored["text"], "Zoé Lebrun");
}

#[tokio::test]
async fn public_api_masks_and_restores() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let mut program = alice.program().await;

    let masked = program
        .post("/api/v1/anonymize", json!({ "text": TEXT, "title": "t" }))
        .await
        .ok();
    assert_eq!(
        masked["anonymized_text"],
        "<PERSON_1> wrote to <EMAIL_ADDRESS_1> about Projet Zephyr"
    );
    assert_eq!(
        masked["detected"],
        json!({ "EMAIL_ADDRESS": 1, "PERSON": 1 })
    );
    let id = masked["session_id"].as_str().unwrap().to_owned();
    let reply = json!({ "session_id": id, "text": "Dear <PERSON_1>, <PERSON_9>" });
    let restored = program
        .post("/api/v1/deanonymize", reply.clone())
        .await
        .ok();
    assert_eq!(restored["text"], "Dear Zoé Lebrun, <PERSON_9>");

    let path = format!("/api/v1/sessions/{id}");
    let status = program.get(&path).await.ok();
    assert_eq!(
        (&status["uses"], &status["status"]),
        (&json!(1), &json!("active"))
    );

    // Another account cannot tell that the session exists.
    let mut other = admin.program().await;
    other.get(&path).await.refused(404);
    other.delete(&path).await.refused(404);
    other
        .post("/api/v1/deanonymize", reply.clone())
        .await
        .refused(404);

    alice
        .post(&format!("/api/mapping-share/{id}/revoke"), json!({}))
        .await
        .ok();
    program
        .post("/api/v1/deanonymize", reply.clone())
        .await
        .refused(410);
    assert_eq!(program.delete(&path).await.status, 204);
    program
        .post("/api/v1/deanonymize", reply)
        .await
        .refused(404);
}

#[tokio::test]
async fn public_api_checks_keys_and_limits() {
    let app = App::new();
    let mut admin = app.admin().await;
    let body = || json!({ "text": "hello" });
    let path = "/api/v1/anonymize";
    assert_eq!(
        app.visitor().post(path, body()).await.refused(401),
        "missing_key"
    );
    // A session cookie is not a key.
    assert_eq!(admin.post(path, body()).await.refused(401), "missing_key");
    let mut wrong = app.visitor().header("x-tv-api-key", "tkv_nope");
    assert_eq!(wrong.post(path, body()).await.refused(401), "invalid_key");

    let mut program = admin.program().await;
    for bad in [
        json!({ "text": "" }),
        json!({ "text": "a".repeat(100_001) }),
        json!({ "text": "a", "expires_in_hours": 0 }),
        json!({ "text": "a", "expires_in_hours": 2161 }),
        json!({ "text": "a", "title": "t".repeat(81) }),
        json!({}),
    ] {
        program.post(path, bad).await.refused(422);
    }
    let blocked = program.post(path, json!({ "text": "MODEL-DOWN" })).await;
    assert_eq!(blocked.refused(503), "detection_failed");
    assert_eq!(
        admin.get("/api/mapping-share").await.ok(),
        json!([]),
        "nothing is stored when the detection fails"
    );

    for _ in 0..23 {
        program.post(path, body()).await.ok();
    }
    let burst = program.post(path, body()).await;
    assert!(burst.headers.contains_key("retry-after"));
    burst.refused(429);

    let keys = admin.get("/api/keys").await.ok();
    assert_eq!(keys[0]["calls_today"], 31);
    let id = keys[0]["id"].as_i64().unwrap();
    assert_eq!(admin.delete(&format!("/api/keys/{id}")).await.status, 204);
    admin.delete(&format!("/api/keys/{id}")).await.refused(404);
    assert_eq!(program.post(path, body()).await.refused(401), "invalid_key");
}

#[tokio::test]
async fn a_key_is_shown_once_and_belongs_to_its_user() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let created = alice
        .post(
            "/api/keys",
            json!({ "label": "ci", "expires_in_days": 3, "kind": "extension" }),
        )
        .await;
    assert_eq!(created.status, 201);
    let created = created.json();
    let key = created["key"].as_str().unwrap();
    let list = alice.get("/api/keys").await;
    assert!(!list.text().contains(key));
    assert_eq!(list.json()[0]["prefix"], key[..12]);
    assert_eq!(admin.get("/api/keys").await.ok(), json!([]));
    let path = format!("/api/keys/{}", created["id"]);
    admin.delete(&path).await.refused(404);
    alice
        .post("/api/keys", json!({ "kind": "other" }))
        .await
        .refused(422);

    // Deleting the account closes its keys.
    let mut program = alice.program().await;
    admin.delete("/api/admin/users/alice").await.ok();
    program
        .post("/api/v1/anonymize", json!({ "text": "x" }))
        .await
        .refused(401);
}

#[tokio::test]
async fn shares_are_usable_by_colleagues_until_they_end() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let mut bruno = app.user(&mut admin, "bruno").await;
    let share = alice
        .post(
            "/api/mapping-share",
            json!({ "content": TEXT, "title": " s " }),
        )
        .await
        .ok();
    let code = share["share_code"].as_str().unwrap().to_owned();
    let translate = json!({ "share_code": code, "text": share["anonymized"] });
    let path = format!("/api/mapping-share/{code}");

    let text = bruno
        .post("/api/mapping-share/translate", translate.clone())
        .await
        .ok();
    assert_eq!(text["text"], TEXT);
    let list = alice.get("/api/mapping-share").await;
    assert!(!list.text().contains("Zoé"), "no real value in the list");
    assert_eq!(list.json()[0]["uses"], 1);
    assert_eq!(list.json()[0]["title"], "s");
    assert_eq!(bruno.get("/api/mapping-share").await.ok(), json!([]));

    // Only the owner manages it, and the export was not allowed.
    for client in [&mut bruno, &mut admin] {
        client
            .post(&format!("{path}/revoke"), json!({}))
            .await
            .refused(404);
        client.delete(&path).await.refused(404);
        client.get(&format!("{path}/export")).await.refused(404);
    }
    alice.get(&format!("{path}/export")).await.refused(404);

    let open = alice
        .post(
            "/api/mapping-share",
            json!({ "content": TEXT, "export_allowed": true }),
        )
        .await
        .ok();
    let open = format!(
        "/api/mapping-share/{}/export",
        open["share_code"].as_str().unwrap()
    );
    bruno.get(&open).await.refused(404);
    let export = alice.get(&open).await.ok();
    assert_eq!(export["token_to_value"]["<PERSON_1>"], "Zoé Lebrun");
    assert_eq!(export["value_to_token"]["Zoé Lebrun"], "<PERSON_1>");

    alice.post(&format!("{path}/revoke"), json!({})).await.ok();
    bruno
        .post("/api/mapping-share/translate", translate)
        .await
        .refused(404);

    let events = admin.get("/api/admin/audit-log?event=share.use").await.ok();
    assert_eq!(events[0]["username"], "bruno");
    let all = admin.get("/api/admin/audit-log?event=all").await.text();
    assert!(!all.contains(&code), "the audit log must not give the code");
}

async fn mask(client: &mut common::Client, text: &str) -> String {
    let answer = client
        .post("/api/mapping-share", json!({ "content": text }))
        .await
        .ok();
    answer["anonymized"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn terms_follow_their_scope() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let mut bruno = app.user(&mut admin, "bruno").await;
    let path = "/api/custom-terms";

    let own = alice
        .post(
            path,
            json!({ "term": " Zephyr ", "label": "projet x", "locked": true }),
        )
        .await
        .ok();
    assert_eq!(own["label"], "PROJET_X");
    assert_eq!(own["locked"], false, "only administrators lock terms");
    assert_eq!(own["scope_username"], "alice");
    assert_eq!(
        mask(&mut alice, "Projet Zephyr").await,
        "Projet <PROJET_X_1>"
    );
    assert_eq!(mask(&mut bruno, "Projet Zephyr").await, "Projet Zephyr");
    assert_eq!(bruno.get(path).await.ok(), json!([]));
    // Not visible to Bruno, so not there for him.
    let own_path = format!("{path}/{}", own["id"]);
    bruno.delete(&own_path).await.refused(404);

    admin
        .post(&format!("{own_path}/deploy"), json!({ "scope": "all" }))
        .await
        .ok();
    assert_eq!(
        mask(&mut bruno, "Projet Zephyr").await,
        "Projet <PROJET_X_1>"
    );
    // What the organisation protects is not shown to him.
    assert_eq!(bruno.get(path).await.ok(), json!([]));
    bruno.delete(&own_path).await.refused(404);

    let locked = admin
        .post(
            path,
            json!({ "term": r"ref-\d+", "is_regex": true, "label": "REF", "locked": true }),
        )
        .await
        .ok();
    assert_eq!(locked["scope_username"], Value::Null);
    assert_eq!(mask(&mut alice, "see REF-42").await, "see <REF_1>");
    alice
        .delete(&format!("{path}/{}", locked["id"]))
        .await
        .refused(404);
    let own = json!({ "term": "Tramontane" });
    let own = alice.post(path, own).await.ok();
    let own_path = format!("{path}/{}", own["id"]);
    let lock = format!("{own_path}/lock");
    admin.post(&lock, json!({})).await.ok();
    let code = alice.delete(&own_path).await.refused(403);
    assert_eq!(code, "term_locked");

    for (bad, code) in [
        (json!({ "term": " " }), "invalid_term"),
        (json!({ "term": "(", "is_regex": true }), "invalid_regex"),
    ] {
        assert_eq!(alice.post(path, bad).await.refused(400), code);
    }
    let import = json!({ "terms": [
        { "term": "Aquilon" }, { "term": "(", "is_regex": true }, { "term": "" },
        { "term": "Sirocco", "scope_username": "bruno", "locked": true },
    ] });
    let result = admin.post(&format!("{path}/import"), import).await.ok();
    assert_eq!(
        (&result["imported"], &result["skipped"]),
        (&json!(2), &json!(2))
    );
    assert_eq!(
        mask(&mut bruno, "Aquilon Sirocco").await,
        "<CUSTOM_TERM_1> <CUSTOM_TERM_2>"
    );
    let count = admin
        .post(
            &format!("{path}/bulk-lock"),
            json!({ "ids": [own["id"]], "locked": true }),
        )
        .await
        .ok();
    assert_eq!(count["count"], 1);
    for route in ["bulk-lock", "import", "1/lock", "1/unlock", "1/deploy"] {
        alice
            .post(&format!("{path}/{route}"), json!({}))
            .await
            .refused(403);
    }
}

#[tokio::test]
async fn categories_can_be_switched_off_by_an_administrator() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let path = "/api/admin/entity-settings";
    let settings = admin.get(path).await.ok();
    assert_eq!(settings["disabled"], json!(["TRANSACTION_AMOUNT"]));
    assert!(settings["available"].as_array().unwrap().len() > 15);
    admin
        .post(path, json!({ "disabled": ["ZZ"] }))
        .await
        .refused(400);
    alice.post(path, json!({})).await.refused(403);
    // Already analysed once: the cached result must not survive the change.
    mask(&mut alice, TEXT).await;
    admin
        .post(path, json!({ "disabled": ["PERSON"] }))
        .await
        .ok();
    assert!(mask(&mut alice, TEXT).await.starts_with("Zoé Lebrun wrote"));
    // An empty choice is a choice: amounts are then masked too.
    admin.post(path, json!({ "disabled": [] })).await.ok();
    assert_eq!(admin.get(path).await.ok()["disabled"], json!([]));
}

#[tokio::test]
async fn preferences_are_texts_and_private() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let path = "/api/preferences";
    assert_eq!(alice.get(path).await.ok(), json!({}));
    alice
        .post(path, json!({ "compact_mode": true, "language": "fr" }))
        .await
        .ok();
    let all = alice.post(path, json!({ "theme": "dark" })).await.ok();
    assert_eq!(
        all,
        json!({ "compact_mode": "true", "language": "fr", "theme": "dark" })
    );
    assert_eq!(admin.get(path).await.ok(), json!({}));
    alice.post(path, json!({ "zz": "1" })).await.refused(400);
    alice.post(path, json!({ "theme": [] })).await.refused(422);
}

/// A large text waits for a pass shared with the gateway. When every pass is
/// taken and nobody may wait, it is refused at once with a time to try again,
/// and nothing is masked or kept. A short text never waits.
#[tokio::test]
async fn a_large_text_is_refused_while_the_large_analyses_are_taken() {
    let limits = AdmissionLimits {
        heavy_bytes: 4_096,
        permits: 1,
        queue: 0,
        wait: Duration::from_secs(5),
    };
    let app = App::adjusted(|options| options.admission = Arc::new(Admission::new(limits)));
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let large = format!("{TEXT}\n{}", "Lorem ipsum dolor sit amet. ".repeat(200));

    let held = app.state.gateway_admission().admit(usize::MAX).unwrap();
    let answer = alice
        .post("/api/mapping-share", json!({ "content": large }))
        .await;
    assert_eq!(answer.headers["retry-after"], "30");
    assert!(!answer.text().contains("Lebrun"));
    assert_eq!(answer.refused(503), "server_busy");
    assert_eq!(alice.get("/api/mapping-share").await.ok(), json!([]));

    let short = json!({ "content": TEXT });
    let short = alice.post("/api/mapping-share", short).await.ok();
    assert!(!short["anonymized"].as_str().unwrap().contains("Lebrun"));

    drop(held);
    let masked = alice
        .post("/api/mapping-share", json!({ "content": large }))
        .await
        .ok();
    assert!(!masked["anonymized"].as_str().unwrap().contains("Lebrun"));
}
