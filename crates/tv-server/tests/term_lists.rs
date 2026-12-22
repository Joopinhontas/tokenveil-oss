//! Lists of protected terms: imported by an administrator, or taken from the
//! directory. They protect everybody, and only administrators know of them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
mod ldap;

use common::{App, Client};
use ldap::{Directory, Mode, SERVICE, SERVICE_PASSWORD, USER_PASSWORD};
use serde_json::{json, Value};

const LISTS: &str = "/api/admin/term-lists";

async fn mask(client: &mut Client, text: &str) -> String {
    let body = json!({ "content": text });
    let answer = client.post("/api/mapping-share", body).await.ok();
    answer["anonymized"].as_str().unwrap().to_owned()
}

fn list(name: &str, text: &str) -> Value {
    json!({ "name": name, "category": "client", "text": text })
}

#[tokio::test]
async fn an_import_is_shown_then_stored_then_replaced_whole() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let text =
        "Nom;Type\nNovalys SAS;client\nOrange;client\nAstrolabe-9;projet\nnovalys sas;client\n";
    let preview = admin
        .post(&format!("{LISTS}/preview"), list("", text))
        .await
        .ok();
    assert_eq!(preview["terms"], 3);
    assert_eq!(preview["categories"], json!({ "CLIENT": 2, "PROJET": 1 }));
    assert_eq!(preview["duplicates"], 1);
    assert_eq!(
        preview["set_aside"],
        json!([{ "term": "Orange", "reason": "common_word" }])
    );
    // Nothing was stored.
    assert_eq!(admin.get(LISTS).await.ok()["lists"], json!([]));
    assert_eq!(mask(&mut alice, "Chez Novalys").await, "Chez Novalys");

    let id = admin.post(LISTS, list("Clients", text)).await.ok()["id"].clone();
    let sites = list("Sites", "Kervoal");
    admin.post(LISTS, sites).await.ok();
    let said = "Novalys, Orange, Astrolabe-9, Kervoal";
    assert_eq!(
        mask(&mut alice, said).await,
        "<CLIENT_1>, Orange, <PROJET_1>, <CLIENT_2>"
    );

    let mut newer = list("Clients", "Orange\nBatirec");
    newer["keep"] = json!(["Orange"]);
    let path = format!("{LISTS}/{id}");
    admin
        .send(axum::http::Method::PUT, &path, Some(newer))
        .await
        .ok();
    assert_eq!(
        mask(&mut alice, said).await,
        "Novalys, <CLIENT_1>, Astrolabe-9, <CLIENT_2>"
    );
    let shown = admin.get(LISTS).await;
    assert!(!shown.text().contains("Batirec"), "the terms stay inside");
    let shown = shown.ok();
    assert_eq!(shown["lists"][0]["name"], "Clients");
    assert_eq!(shown["lists"][0]["terms"], 2);
    admin.delete(&path).await.ok();
    admin.delete(&path).await.refused(404);
    assert_eq!(
        mask(&mut alice, "Batirec, Kervoal").await,
        "Batirec, <CLIENT_1>"
    );
}

#[tokio::test]
async fn an_employee_never_sees_what_the_organisation_protects() {
    let app = App::new();
    let mut admin = app.admin().await;
    let mut alice = app.user(&mut admin, "alice").await;
    let id = admin.post(LISTS, list("Merger", "Novalys")).await.ok()["id"].clone();
    let one = json!({ "term": "Zephyr", "label": "PROJECT" });
    let common = admin.post("/api/custom-terms", one).await.ok();
    alice.get(LISTS).await.refused(403);
    let preview = format!("{LISTS}/preview");
    alice.post(&preview, list("", "x")).await.refused(403);
    let path = format!("{LISTS}/{id}");
    alice.delete(&path).await.refused(403);
    assert_eq!(alice.get("/api/custom-terms").await.ok(), json!([]));
    let path = format!("/api/custom-terms/{}", common["id"]);
    alice.delete(&path).await.refused(404);

    // Neither the terms nor the name of the list are in the audit log.
    let log = admin.get("/api/admin/audit-log?event=all").await.text();
    assert!(
        log.contains("terms.list.create") && log.contains("1 terms"),
        "{log}"
    );
    for secret in ["Merger", "Novalys", "Zephyr"] {
        assert!(!log.contains(secret), "{secret} in {log}");
    }
}

#[tokio::test]
async fn what_cannot_be_stored_says_why() {
    let app = App::new();
    let mut admin = app.admin().await;
    for (form, code) in [
        (list("", "Novalys"), "invalid_name"),
        (list("Clients", "Orange\n12"), "no_terms"),
        (list("Clients", ""), "no_terms"),
    ] {
        assert_eq!(admin.post(LISTS, form).await.refused(400), code);
    }
    let many: String = (0..100_001).map(|n| format!("Zyntea{n:06}\n")).collect();
    let refused = admin.post(LISTS, list("Clients", &many)).await;
    assert_eq!(refused.refused(400), "too_many_terms");
    let hidden = json!({ "term": "\u{0}pattern:.*", "label": "X" });
    let refused = admin.post("/api/custom-terms", hidden).await;
    // Trimmed by nothing: refused.
    assert_eq!(refused.refused(400), "invalid_term");
}

#[tokio::test]
async fn the_directory_protects_its_people_when_asked() {
    let directory = Directory::start(Mode::Tls).await;
    let app = App::new();
    let mut admin = app.admin().await;
    let choice = format!("{LISTS}/directory");
    let put = axum::http::Method::PUT;
    let people = json!({ "people": true });
    let refused = admin.send(put.clone(), &choice, Some(people.clone())).await;
    assert_eq!(refused.refused(409), "ldap_off");
    let form = json!({
        "LDAP_SERVER": format!("ldaps://localhost:{}", directory.port),
        "LDAP_BASE_DN": "dc=example",
        "LDAP_SEARCH_FILTER": "(uid={username})",
        "LDAP_BIND_DN": SERVICE,
        "LDAP_BIND_PASSWORD": SERVICE_PASSWORD,
    });
    admin.post("/api/admin/ldap-config", form).await.ok();
    let backend = json!({ "backend": "ldap" });
    admin.post("/api/admin/auth-backend", backend).await.ok();
    let martin = "uid=pmartin,ou=people,dc=example";
    directory.add(
        martin,
        &[
            ("uid", "pmartin"),
            ("displayName", "Pierre Martin"),
            ("mail", "pierre.martin@novalys.example"),
        ],
    );
    directory.add(
        "cn=Cellule Kervoal,ou=groups,dc=example",
        &[
            ("objectClass", "groupOfNames"),
            ("cn", "Cellule Kervoal"),
            ("member", martin),
        ],
    );
    let said = "Pierre Martin (pmartin) and another pierre of Cellule Kervoal";
    let mut carla = app.visitor();
    let body = json!({ "username": "carla", "password": USER_PASSWORD });
    carla.post("/api/login", body).await.ok();
    // Off until somebody asks for it.
    app.state.check_directory().await.unwrap();
    assert_eq!(mask(&mut carla, said).await, said);

    admin
        .send(put.clone(), &choice, Some(people.clone()))
        .await
        .ok();
    assert_eq!(
        mask(&mut carla, said).await,
        "<PERSON_1> (<SYSTEM_USER_1>) and another pierre of Cellule Kervoal"
    );
    let both = json!({ "people": true, "groups": true });
    admin.send(put.clone(), &choice, Some(both)).await.ok();
    let masked = mask(&mut carla, said).await;
    assert!(masked.ends_with("of <GROUP_1>"), "{masked}");
    let shown = admin.get(LISTS).await;
    assert!(!shown.text().contains("Martin"));
    let shown = shown.ok();
    assert_eq!(shown["directory"]["people"], true);
    assert_eq!(shown["lists"][0]["kind"], "directory");
    let id = shown["lists"][0]["id"].clone();
    admin.delete(&format!("{LISTS}/{id}")).await.refused(404);

    // A silent directory takes nothing back, and refuses a new choice.
    directory.fall_silent(true);
    app.state.check_directory().await.unwrap();
    assert!(mask(&mut carla, said).await.starts_with("<PERSON_1>"));
    let answer = admin.send(put.clone(), &choice, Some(people)).await;
    assert_eq!(answer.status.as_u16(), 503);
    directory.fall_silent(false);

    let off = json!({ "people": false, "groups": false });
    admin.send(put, &choice, Some(off)).await.ok();
    assert_eq!(mask(&mut carla, said).await, said);
}

/// Finds nothing: what is left is the work of the server.
struct Blind;

impl tv_core::Engine for Blind {
    fn version(&self) -> &str {
        "blind"
    }

    fn detect(
        &self,
        _: &str,
        _: &tv_core::DetectOptions,
    ) -> Result<Vec<tv_core::Span>, tv_core::EngineError> {
        Ok(Vec::new())
    }
}

/// `cargo test -p tv-server --test term_lists -- --ignored --nocapture`
#[tokio::test]
#[ignore = "a measure, not a check"]
async fn cost_of_long_lists() {
    for count in [0, 1_000, 50_000] {
        let app = App::adjusted(|options| options.engine = std::sync::Arc::new(Blind));
        let mut admin = app.admin().await;
        let names: String = (0..count).map(|n| format!("Zyntea{n:05} Nord\n")).collect();
        let start = std::time::Instant::now();
        if count > 0 {
            admin.post(LISTS, list("Clients", &names)).await.ok();
        }
        let stored = start.elapsed();
        let mut sent = Vec::new();
        for turn in 0..20 {
            let start = std::time::Instant::now();
            let text = format!("Question {turn} about the meeting of Tuesday.");
            mask(&mut admin, &text).await;
            sent.push(start.elapsed());
        }
        let first = sent[0];
        sent.sort();
        let start = std::time::Instant::now();
        app.state.gateway_options().unwrap();
        println!(
            "{count:>6} terms: stored in {stored:.1?}, first text {first:.1?}, \
             next ones {:.1?} (median), options of a gateway request {:.1?}",
            sent[sent.len() / 2],
            start.elapsed()
        );
    }
}
