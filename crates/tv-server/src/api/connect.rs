//! What connects the coding agents of a workstation: a script for the employee, ready files for the
//! administrator. Neither holds a key.

use axum::extract::Path;
use axum::http::{header, Method};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use serde_json::{json, Value};
use tv_clients::{managed, script, Action, Client, Connection, Key, Mode, System};

use crate::error::{ApiError, ApiResult};
use crate::origin::Origin;
use crate::routes::{route, Access, Route};

pub fn routes() -> Vec<Route> {
    let files = "/api/admin/managed-settings";
    vec![
        // Run before anybody signed in: `curl ... | sh`.
        route(Method::GET, "/connect/{file}", Access::Public, connect),
        route(
            Method::GET,
            "/disconnect/{file}",
            Access::Public,
            disconnect,
        ),
        route(Method::GET, files, Access::Admin, managed_settings),
    ]
}

async fn connect(origin: Origin, Path(file): Path<String>) -> ApiResult<Response> {
    answer(&origin, &file, Action::Connect)
}

async fn disconnect(origin: Origin, Path(file): Path<String>) -> ApiResult<Response> {
    answer(&origin, &file, Action::Disconnect)
}

fn answer(origin: &Origin, file: &str, action: Action) -> ApiResult<Response> {
    let (name, extension) = file.split_once('.').unwrap_or((file, ""));
    let client = [Client::ClaudeCode, Client::Codex]
        .into_iter()
        .find(|client| client.id() == name)
        .ok_or_else(ApiError::not_found)?;
    let system = match extension {
        "sh" => System::Unix,
        "ps1" => System::Windows,
        _ => return Err(ApiError::not_found()),
    };
    let gateway = gateway(origin);
    let script = script(client, system, action, gateway.as_deref()).map_err(unusable)?;
    // Plain text, so that a browser shows it to who wants to read it first.
    Ok((
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        script,
    )
        .into_response())
}

/// The address that the visitor used, when a key can travel to it.
fn gateway(origin: &Origin) -> Option<String> {
    let scheme = if origin.https { "https" } else { "http" };
    let address = format!("{scheme}://{}/gateway", origin.host);
    let usable = origin.https || Connection::new(&address, Mode::Local, None).is_ok();
    usable.then_some(address)
}

fn unusable(error: tv_clients::Error) -> ApiError {
    ApiError::bad_request("invalid_address", error.to_string())
}

#[derive(Serialize)]
struct File {
    system: &'static str,
    client: &'static str,
    path: &'static str,
    content: String,
}

/// Settings that an administrator installs on the workstations, so that nobody leaves the gateway.
async fn managed_settings(origin: Origin) -> ApiResult<Json<Value>> {
    let Some(gateway) = gateway(&origin) else {
        return Ok(Json(json!({ "gateway": null, "files": [] })));
    };
    // No key is written there: each employee adds his own with the script.
    let no_key = Key::new("none").map_err(unusable)?;
    let connection = Connection::new(&gateway, Mode::Company, Some(no_key)).map_err(unusable)?;
    let file = |system, kind, client: Client, path| -> ApiResult<File> {
        let content = match client {
            Client::ClaudeCode => managed::claude_code(&connection, kind),
            Client::Codex => managed::codex(&connection, kind),
        };
        Ok(File {
            system,
            client: client.id(),
            path,
            content: content.map_err(unusable)?,
        })
    };
    let (claude, codex) = (Client::ClaudeCode, Client::Codex);
    let files = [
        file(
            "linux",
            System::Unix,
            claude,
            "/etc/claude-code/managed-settings.json",
        )?,
        file(
            "linux",
            System::Unix,
            codex,
            "/etc/codex/managed_config.toml",
        )?,
        file(
            "macos",
            System::Unix,
            claude,
            "/Library/Application Support/ClaudeCode/managed-settings.json",
        )?,
        file(
            "macos",
            System::Unix,
            codex,
            "/etc/codex/managed_config.toml",
        )?,
        file(
            "windows",
            System::Windows,
            claude,
            r"C:\Program Files\ClaudeCode\managed-settings.json",
        )?,
        file(
            "windows",
            System::Windows,
            codex,
            r"%USERPROFILE%\.codex\managed_config.toml",
        )?,
    ];
    Ok(Json(json!({ "gateway": gateway, "files": files })))
}
