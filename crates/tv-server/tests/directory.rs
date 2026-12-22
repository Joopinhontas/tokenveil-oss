//! Sign-in with a company directory.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
mod ldap;

use common::{App, Client, PASSWORD};
use ldap::{Directory, Mode, SERVICE, SERVICE_PASSWORD, USER_PASSWORD};
use serde_json::{json, Value};

const CONFIG: &str = "/api/admin/ldap-config";

fn form(server: &str) -> Value {
    json!({
        "LDAP_SERVER": server,
        "LDAP_BASE_DN": "dc=example",
        "LDAP_SEARCH_FILTER": "(uid={username})",
        "LDAP_BIND_DN": SERVICE,
        "LDAP_BIND_PASSWORD": SERVICE_PASSWORD,
    })
}

async fn configured(app: &App, config: &Value) -> Client {
    let mut admin = app.admin().await;
    admin.post(CONFIG, config.clone()).await.ok();
    let backend = json!({ "backend": "ldap" });
    admin.post("/api/admin/auth-backend", backend).await.ok();
    admin
}

async fn login(app: &App, name: &str, password: &str) -> (Client, common::Answer) {
    let mut client = app.visitor();
    let body = json!({ "username": name, "password": password });
    let answer = client.post("/api/login", body).await;
    (client, answer)
}

#[tokio::test]
async fn employees_sign_in_over_ldaps_and_starttls() {
    for (mode, scheme) in [(Mode::Tls, "ldaps"), (Mode::Plain, "ldap")] {
        let directory = Directory::start(mode).await;
        let app = App::new();
        let server = format!("{scheme}://localhost:{}", directory.port);
        let mut admin = configured(&app, &form(&server)).await;
        let tested = admin.post(&format!("{CONFIG}/test"), form(&server)).await;
        assert_eq!(tested.ok(), json!({ "ok": true }));

        let (mut carla, answer) = login(&app, "carla", USER_PASSWORD).await;
        answer.ok();
        let groups = carla.get("/api/account").await.ok()["groups"].to_string();
        assert!(groups.contains("cn=sales") && groups.contains("cn=staff"));
        carla.get("/api/admin/users").await.refused(403);

        // Wrong password, unknown name, two entries, filter injection.
        for (name, password) in [
            ("carla", "wrong"),
            ("nobody", USER_PASSWORD),
            ("twin", USER_PASSWORD),
            ("*", USER_PASSWORD),
            ("carla)(uid=*", USER_PASSWORD),
        ] {
            login(&app, name, password).await.1.refused(401);
        }
        let before = directory.binds.lock().unwrap().len();
        let (_, answer) = login(&app, "carla", "").await;
        assert!(answer.status.is_client_error());
        assert_eq!(directory.binds.lock().unwrap().len(), before);
        // No password ever left in clear.
        assert!(directory.binds.lock().unwrap().iter().all(|(_, tls)| *tls));
    }
}

#[tokio::test]
async fn an_unknown_certificate_is_refused() {
    let directory = Directory::start(Mode::Untrusted).await;
    let app = App::new();
    let server = format!("ldaps://localhost:{}", directory.port);
    let mut admin = configured(&app, &form(&server)).await;
    let tested = admin.post(&format!("{CONFIG}/test"), form(&server)).await;
    assert_eq!(tested.ok()["code"], "ldap_certificate");
    let (_, answer) = login(&app, "carla", USER_PASSWORD).await;
    assert_eq!(answer.refused(503), "directory_unavailable");
    assert!(directory.names().is_empty());
    // The local administrator is the way back in.
    login(&app, "root", PASSWORD).await.1.ok();
}

/// The free text of a directory can name an account: it stays in the log.
#[tokio::test]
async fn a_failed_test_has_a_code_and_never_quotes_the_directory() {
    let plain = Directory::start(Mode::Plain).await;
    let refusing = Directory::start(Mode::NoStartTls).await;
    let server = |directory: &Directory| format!("ldap://localhost:{}", directory.port);
    let changed = |field: &str, value: &str| {
        let mut form = form(&server(&plain));
        form[field] = json!(value);
        form
    };
    let cases = [
        (form(&server(&refusing)), "ldap_not_encrypted"),
        (
            changed("LDAP_BIND_PASSWORD", "wrong"),
            "ldap_account_refused",
        ),
        (changed("LDAP_BIND_PASSWORD", ""), "ldap_password_missing"),
        (
            changed("LDAP_SEARCH_FILTER", "(uid=x)"),
            "ldap_filter_invalid",
        ),
        (changed("LDAP_BASE_DN", ""), "ldap_base_missing"),
        (changed("LDAP_SERVER", "http://x"), "ldap_server_invalid"),
        (form("ldap://127.0.0.1:1"), "ldap_unreachable"),
    ];
    let app = App::new();
    let mut admin = app.admin().await;
    for (form, code) in cases {
        let answer = admin.post(&format!("{CONFIG}/test"), form).await;
        assert!(!answer.text().contains("secret detail"), "{code}");
        assert_eq!(answer.ok()["code"], code);
    }

    // The same words on the health page.
    admin.post(CONFIG, form(&server(&refusing))).await.ok();
    let backend = json!({ "backend": "ldap" });
    admin.post("/api/admin/auth-backend", backend).await.ok();
    let health = admin.get("/api/admin/health").await;
    assert!(!health.text().contains("secret detail"));
    let health = health.ok();
    let checks = health.as_array().or(health["checks"].as_array()).unwrap();
    let check = checks.iter().find(|c| c["id"] == "directory").unwrap();
    assert_eq!(check["code"], "ldap_not_encrypted");
}

#[tokio::test]
async fn groups_open_the_door_and_choose_the_tenant() {
    let directory = Directory::start(Mode::Tls).await;
    let app = App::new();
    let mut config = form(&format!("ldaps://localhost:{}", directory.port));
    config["LDAP_REQUIRE_GROUP_DN"] = json!("CN=sales, ou=groups,dc=example");
    let mut admin = configured(&app, &config).await;
    let tenants = "/api/admin/ldap-tenants";
    let tenant = json!({ "name": "Sales", "group_dn": "cn=sales,ou=groups,dc=example" });
    let id = admin.post(tenants, tenant).await.ok()["id"].clone();
    let rows = admin.get(tenants).await.ok();
    assert_eq!(rows[0]["current_count"], 1);

    login(&app, "carla", USER_PASSWORD).await.1.ok();
    let (_, answer) = login(&app, "denis", USER_PASSWORD).await;
    assert_eq!(answer.refused(403), "not_in_group");

    let one = format!("{tenants}/{id}");
    let renamed = json!({ "name": "Trade", "group_dn": "cn=away,dc=elsewhere" });
    admin.patch(&one, renamed).await.ok();
    login(&app, "carla", USER_PASSWORD).await.1.ok();
    admin.delete(&one).await.ok();
    admin.delete(&one).await.refused(404);
}

#[tokio::test]
async fn the_service_password_stays_hidden_and_never_changes_server() {
    let directory = Directory::start(Mode::Plain).await;
    let app = App::new();
    let mut config = form(&format!("ldap://localhost:{}", directory.port));
    let mut admin = configured(&app, &config).await;
    let shown = admin.get(CONFIG).await;
    assert!(!shown.text().contains(SERVICE_PASSWORD));
    let mask = shown.ok()["LDAP_BIND_PASSWORD"].clone();
    config["LDAP_BIND_PASSWORD"] = mask;
    let tested = admin.post(&format!("{CONFIG}/test"), config.clone()).await;
    assert_eq!(tested.ok()["ok"], true);
    config["LDAP_SERVER"] = json!("ldap://attacker.example");
    for path in [CONFIG.to_owned(), format!("{CONFIG}/test")] {
        let answer = admin.post(&path, config.clone()).await;
        assert_eq!(answer.refused(400), "password_needed");
    }
}

#[tokio::test]
async fn the_plain_text_choice_is_kept_for_the_same_server_only() {
    let app = App::new();
    let mut config = form("ldap://ldap.example");
    config["LDAP_ALLOW_PLAIN"] = json!("true");
    let mut admin = configured(&app, &config).await;
    admin.post(CONFIG, form("ldap://ldap.example")).await.ok();
    assert_eq!(admin.get(CONFIG).await.ok()["LDAP_ALLOW_PLAIN"], "true");
    admin.post(CONFIG, form("ldap://other.example")).await.ok();
    assert_eq!(admin.get(CONFIG).await.ok()["LDAP_ALLOW_PLAIN"], "false");
}
