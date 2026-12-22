//! What the server gives to connect the coding agents of a workstation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::App;
use serde_json::{json, Value};
use tv_server::ImposedSettings;

const SCRIPT: &str = "/connect/claude-code.sh";

#[tokio::test]
async fn a_visitor_gets_the_script_for_the_address_he_used() {
    let app = App::with(ImposedSettings {
        trusted_proxies: Some(vec!["10.0.0.2/32".parse().unwrap()]),
        ..ImposedSettings::default()
    });
    let mut visitor = app.visitor();
    // The proxy of the company, then nobody in particular.
    visitor.address = "10.0.0.2:1000".parse().unwrap();
    for (name, value) in [("host", "veil.example.com"), ("x-forwarded-proto", "https")] {
        visitor.headers.insert(name, value.parse().unwrap());
    }
    for (path, word) in [
        (SCRIPT, "action='connect'"),
        ("/disconnect/claude-code.sh", "action='disconnect'"),
        ("/connect/codex.sh", "model_provider\t\"tokenveil\""),
        ("/connect/codex.ps1", "$action = 'connect'"),
        ("/disconnect/claude-code.ps1", "$action = 'disconnect'"),
    ] {
        let answer = visitor.get(path).await;
        assert!(answer.status.is_success(), "{path}");
        assert_eq!(answer.headers["content-type"], "text/plain; charset=utf-8");
        let text = answer.text();
        assert!(text.contains(word), "{path}");
        assert!(
            text.contains("'https://veil.example.com/gateway'"),
            "{path}"
        );
    }
    for path in ["/connect/other.sh", "/connect/codex", "/connect/codex.exe"] {
        assert_eq!(visitor.get(path).await.refused(404), "not_found");
    }
    // A name that would end the quotes of the script.
    visitor
        .headers
        .insert("host", "veil.example.com';id;'".parse().unwrap());
    assert_eq!(visitor.get(SCRIPT).await.refused(400), "invalid_address");
}

#[tokio::test]
async fn a_key_never_travels_in_clear() {
    let app = App::new();
    let mut admin = app.admin().await;
    let files = "/api/admin/managed-settings";
    admin
        .headers
        .insert("host", "veil.example.com".parse().unwrap());
    let script = admin.get(SCRIPT).await.text();
    assert!(script.contains("gateway=''") && !script.contains("veil.example.com"));
    assert_eq!(admin.get(files).await.ok()["gateway"], Value::Null);

    // On the machine of the server, for a trial.
    admin
        .headers
        .insert("host", "localhost:8500".parse().unwrap());
    let script = admin.get(SCRIPT).await.text();
    assert!(script.contains("gateway='http://localhost:8500/gateway'"));
    let ready = admin.get(files).await.ok();
    let ready = ready["files"].as_array().unwrap();
    assert_eq!(ready.len(), 6);
    for file in ready {
        let content = file["content"].as_str().unwrap();
        assert!(content.contains("http://localhost:8500/gateway/"));
        if file["client"] == "claude-code" {
            let settings: Value = serde_json::from_str(content).unwrap();
            assert_eq!(settings["allowedProviders"][0], "customEndpoint");
        }
    }
}

/// Nothing names a proxy: an employee who reaches the server by himself is not
/// one, even from a private address, and what he writes in `X-Forwarded-*`
/// proves nothing.
#[tokio::test]
async fn an_employee_of_the_network_is_not_a_proxy() {
    let app = App::new();
    app.admin().await;
    let mut employee = app.visitor();
    // Not a network that Docker gives to the containers of a test either.
    employee.address = "10.77.3.50:1000".parse().unwrap();
    // One guess for each account, each under another address.
    let mut answers = Vec::new();
    for guess in 0..25 {
        let claimed = format!("198.51.100.{guess}").parse().unwrap();
        employee.headers.insert("x-forwarded-for", claimed);
        let body = json!({ "username": format!("user{guess}"), "password": "a guess" });
        answers.push(employee.post("/api/login", body).await.status.as_u16());
    }
    assert_eq!(answers[..20], [401; 20]);
    assert_eq!(answers[20..], [429; 5]);

    // Neither do they choose the address written in a script.
    for (name, value) in [
        ("host", "veil.example.com"),
        ("x-forwarded-proto", "https"),
        ("x-forwarded-host", "elsewhere.example.com"),
    ] {
        employee.headers.insert(name, value.parse().unwrap());
    }
    let script = employee.get(SCRIPT).await.text();
    assert!(script.contains("gateway=''"), "{script}");
}
