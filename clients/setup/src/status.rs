use std::path::Path;

use serde_json::Value;

use crate::document::Document;
use crate::state::{self, State};
use crate::{claude, codex, Client, Environment, Error};

/// How serious a [`Finding`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Model calls leave without going through TokenVeil.
    Bypass,
    /// The client does not work as set up.
    Broken,
    /// Works, with a risk worth knowing.
    Warning,
}

/// One problem, with what to do about it. Never contains a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub level: Level,
    pub text: String,
}

/// State of one client, read from its files. Says nothing about whether the gateway answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// Gateway address the client uses, when it is connected.
    pub gateway: Option<String>,
    pub findings: Vec<Finding>,
}

impl Status {
    /// Connected, and nothing found that avoids the gateway or breaks the client.
    pub fn is_protected(&self) -> bool {
        let serious = |finding: &Finding| finding.level != Level::Warning;
        self.gateway.is_some() && !self.findings.iter().any(serious)
    }
}

/// Reads the state of a client, for the current directory and shell.
pub fn status(client: Client, environment: &Environment) -> Result<Status, Error> {
    let file = environment.settings(client);
    let mut findings = Vec::new();
    let mut add = |level, text: String| findings.push(Finding { level, text });
    let Some(state) = State::load(environment, client)? else {
        return Ok(Status {
            gateway: None,
            findings,
        });
    };
    let current = state::read(&file)?.map(|o| o.text).unwrap_or_default();
    let document = match client {
        Client::ClaudeCode => Document::json(&current),
        Client::Codex => Document::toml(&current),
    }
    .ok_or(Error::Syntax {
        path: file.clone(),
        format: "configuration",
    })?;

    for change in &state.changes {
        let path: Vec<&str> = change.path.iter().map(String::as_str).collect();
        if document.get(&path).as_ref() != Some(&change.after) {
            let name = change.path.join(".");
            let level = match name.as_str() {
                "env.ANTHROPIC_BASE_URL" | "model_provider" => Level::Bypass,
                _ if path.ends_with(&["base_url"]) => Level::Bypass,
                _ => Level::Broken,
            };
            let shown = file.display();
            add(
                level,
                format!("`{name}` was changed in {shown} since the setup: run the setup again"),
            );
        }
    }
    let base: &[&str] = match client {
        Client::ClaudeCode => &claude::BASE_URL,
        Client::Codex => &codex::BASE_URL,
    };
    let gateway = document
        .get(base)
        .and_then(|value| value.as_str().map(str::to_owned));

    let key = environment.key_file(client);
    let needs_key = current.contains(&*key.to_string_lossy());
    match state::read(&key)? {
        None if needs_key => add(
            Level::Broken,
            "your TokenVeil key is missing: run the setup again".into(),
        ),
        Some(found) if found.mode & 0o077 != 0 => add(
            Level::Warning,
            format!(
                "other users can read {}: run the setup again",
                key.display()
            ),
        ),
        _ => {}
    }
    match client {
        Client::ClaudeCode => check_claude(environment, &document, gateway.as_deref(), &mut add),
        Client::Codex => check_codex(environment, &document, &mut add)?,
    }
    Ok(Status { gateway, findings })
}

fn check_claude(
    environment: &Environment,
    document: &Document,
    gateway: Option<&str>,
    add: &mut impl FnMut(Level, String),
) {
    for name in claude::BYPASSES {
        if environment.has(name) || is_set(document.get(&["env", name])) {
            add(
                Level::Bypass,
                format!("{name} is set: Claude Code ignores the gateway. Remove it"),
            );
        }
    }
    let project = environment.project.iter().flat_map(|directory| {
        ["settings.json", "settings.local.json"].map(|name| directory.join(".claude").join(name))
    });
    for path in project.chain([environment.managed_claude.clone()]) {
        // A project can open inside the user's own configuration directory.
        if path == environment.settings(Client::ClaudeCode) {
            continue;
        }
        check_override(&path, gateway, add);
    }
    if !environment.managed_claude.exists() {
        add(
            Level::Warning,
            "a repository can carry its own `.claude/settings.json` and redirect Claude Code: \
             only managed settings prevent it, see docs/lockdown.md"
                .into(),
        );
    }
}

/// Settings of a project or of the administrator win over the user's.
fn check_override(path: &Path, gateway: Option<&str>, add: &mut impl FnMut(Level, String)) {
    let Ok(Some(found)) = state::read(path) else {
        return;
    };
    let shown = path.display();
    let Some(document) = Document::json(&found.text) else {
        add(Level::Warning, format!("{shown} is not valid JSON"));
        return;
    };
    let address = document.get(&claude::BASE_URL);
    if address.is_some() && address.as_ref().and_then(Value::as_str) != gateway {
        add(
            Level::Bypass,
            format!("{shown} sends Claude Code to another address"),
        );
    }
    for name in claude::BYPASSES {
        if is_set(document.get(&["env", name])) {
            add(Level::Bypass, format!("{shown} sets {name}"));
        }
    }
}

/// Profiles live in `NAME.config.toml`, and in `[profiles.NAME]` for older versions.
fn check_codex(
    environment: &Environment,
    document: &Document,
    add: &mut impl FnMut(Level, String),
) -> Result<(), Error> {
    let mut profiles = match document.get(&["profiles"]) {
        Some(Value::Object(profiles)) => profiles
            .into_iter()
            .map(|(name, profile)| (name, profile.get("model_provider").cloned()))
            .collect(),
        _ => Vec::new(),
    };
    for entry in std::fs::read_dir(&environment.codex).into_iter().flatten() {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(name) = name.strip_suffix(".config.toml") else {
            continue;
        };
        let text = state::read(&entry.path())?.map(|profile| profile.text);
        let profile = text.as_deref().and_then(Document::toml);
        let provider = profile.and_then(|profile| profile.get(&["model_provider"]));
        profiles.push((name.to_owned(), provider));
    }
    for (name, provider) in profiles {
        if provider.is_some_and(|provider| provider != codex::PROVIDER) {
            add(
                Level::Bypass,
                format!("the Codex profile `{name}` uses another provider"),
            );
        }
    }
    Ok(())
}

/// Same reading as Claude Code: `0`, `false` and an empty value mean off.
fn is_set(value: Option<Value>) -> bool {
    value
        .as_ref()
        .and_then(Value::as_str)
        .is_some_and(|value| !matches!(value, "" | "0" | "false"))
}
