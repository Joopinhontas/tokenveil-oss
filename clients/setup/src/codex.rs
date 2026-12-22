//! Codex: `~/.codex/config.toml`.
//!
//! A custom provider rather than `openai_base_url`: the built-in provider keeps conversation state
//! in a WebSocket and lets the provider write summaries nobody else can read.

use std::path::Path;

use serde_json::{json, Value};

use crate::connection::{Connection, Mode, KEY_HEADER};
use crate::environment::KEY_FILE;
use crate::plan::Setting;
use crate::{Client, Error, System};

pub(crate) const PROVIDER: &str = "tokenveil";
pub(crate) const BASE_URL: [&str; 3] = ["model_providers", PROVIDER, "base_url"];

pub(crate) fn settings(connection: &Connection, secret: &str, chatgpt: bool) -> Vec<Setting> {
    let own_login = connection.mode != Mode::Company;
    let path = if own_login && chatgpt {
        "chatgpt"
    } else {
        "openai/v1"
    };
    let provider = |name: &'static str, value: Value, why| {
        Setting::new(&["model_providers", PROVIDER, name], value, why)
    };
    let mut settings = vec![
        Setting::new(
            &["model_provider"],
            PROVIDER,
            "send model calls through TokenVeil",
        ),
        provider("name", json!("TokenVeil"), "name shown by Codex"),
        Setting::new(&BASE_URL, connection.url(path), "address of the gateway"),
        provider("wire_api", json!("responses"), "protocol"),
    ];
    if own_login {
        settings.push(provider(
            "requires_openai_auth",
            json!(true),
            "keep your own login",
        ));
    } else {
        let auth = |name, value: Value| {
            Setting::new(
                &["model_providers", PROVIDER, "auth", name],
                value,
                "authenticate with your TokenVeil key",
            )
        };
        let (command, args) = read_command(secret);
        settings.push(auth("command", json!(command)));
        settings.push(auth("args", args));
    }
    if let (Mode::Personal, Some(key)) = (connection.mode, &connection.key) {
        settings.push(
            Setting::new(
                &["model_providers", PROVIDER, "http_headers", KEY_HEADER],
                key.expose(),
                "add your TokenVeil key next to your own login",
            )
            .hidden(),
        );
    }
    settings.push(Setting::new(
        &["analytics", "enabled"],
        false,
        "no usage events to the provider",
    ));
    settings.push(Setting::new(
        &["feedback", "enabled"],
        false,
        "/feedback uploads the real conversation",
    ));
    settings
}

/// The command that prints the key file of one person, whose path is known.
fn read_command(file: &str) -> (&'static str, Value) {
    match (System::HERE, file.rsplit_once('\\')) {
        (System::Windows, Some((folder, name))) => (
            "cmd",
            json!(["/d", "/c", type_file(&folder.replace('&', "^&"), name)]),
        ),
        _ => ("/bin/cat", json!([file])),
    }
}

/// For `cmd`. `cd` takes a path with spaces as it is. Quotes would not survive: Codex escapes them
/// in a way that `cmd` does not read.
fn type_file(folder: &str, name: &str) -> String {
    format!("cd /d {folder}&type {name}")
}

/// True when Codex is signed in with a ChatGPT plan, whose calls go to another address.
/// Reads the kind of login only.
pub(crate) fn signed_in_with_chatgpt(home: &Path) -> bool {
    #[derive(serde::Deserialize)]
    struct Login {
        auth_mode: Option<String>,
    }
    std::fs::read(home.join("auth.json"))
        .ok()
        .and_then(|data| serde_json::from_slice::<Login>(&data).ok())
        .and_then(|login| login.auth_mode)
        .is_some_and(|mode| mode.eq_ignore_ascii_case("chatgpt"))
}

/// The same settings for any user of a workstation: each reads the key of his own folder.
pub(crate) fn shared(connection: &Connection, system: System) -> Vec<Setting> {
    let (command, args) = match system {
        System::Unix => (
            "/bin/sh",
            json!([
                "-c",
                format!("exec cat \"${{CODEX_HOME:-$HOME/.codex}}/{KEY_FILE}\"")
            ]),
        ),
        System::Windows => (
            "cmd",
            json!(["/d", "/c", type_file("%USERPROFILE%\\.codex", KEY_FILE)]),
        ),
    };
    let mut wanted = settings(connection, "", false);
    for setting in &mut wanted {
        // Codex expands nothing in arguments.
        if setting.path.ends_with(&["auth", "command"]) {
            setting.value = json!(command);
        } else if setting.path.ends_with(&["auth", "args"]) {
            setting.value = args.clone();
        }
    }
    wanted
}

/// Content of `managed_config.toml`, which wins over the user's own settings.
///
/// The key stays personal: each employee still connects once.
pub fn managed(connection: &Connection, system: System) -> Result<String, Error> {
    let mut wanted = shared(connection, system);
    wanted.retain(|setting| !setting.secret);
    crate::plan::render(Client::Codex, &wanted)
}
