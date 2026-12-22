use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::document::Document;
use crate::state::{self, Change, Original, State};
use crate::{claude, codex, Client, Connection, Environment, Error, Mode};

/// One value we want in a client's configuration.
pub(crate) struct Setting {
    pub(crate) path: Vec<&'static str>,
    pub(crate) value: Value,
    pub(crate) why: &'static str,
    /// The value is a credential: never print it.
    pub(crate) secret: bool,
}

impl Setting {
    pub(crate) fn new(path: &[&'static str], value: impl Into<Value>, why: &'static str) -> Self {
        Self {
            path: path.to_vec(),
            value: value.into(),
            why,
            secret: false,
        }
    }

    pub(crate) fn hidden(mut self) -> Self {
        self.secret = true;
        self
    }
}

/// Changes that are ready but not made. `Display` lists them, without any credential.
pub struct Plan<'a> {
    environment: &'a Environment,
    client: Client,
    lines: Vec<String>,
    /// Configuration to write, or to delete when `None`. Absent when already as wanted.
    target: Option<Option<Original>>,
    /// Key file to write, or to delete when `None`.
    key: Option<Option<String>>,
    /// State to save, or to delete when `None`.
    state: Option<State>,
}

impl Plan<'_> {
    /// True when everything is already as wanted.
    pub fn is_empty(&self) -> bool {
        self.target.is_none() && self.key.is_none()
    }

    /// Makes the changes. The backup is written first, so a failure can always be undone.
    pub fn apply(self) -> Result<(), Error> {
        let file = self.environment.settings(self.client);
        let key = self.environment.key_file(self.client);
        if let Some(state) = &self.state {
            state.save(self.environment, self.client)?;
        }
        if let Some(Some(secret)) = &self.key {
            state::write(&key, secret, 0o600)?;
        }
        match &self.target {
            Some(Some(target)) => state::write(&file, &target.text, target.mode)?,
            Some(None) => state::delete(&file)?,
            None => {}
        }
        if let Some(None) = self.key {
            state::delete(&key)?;
        }
        if self.state.is_none() {
            State::delete(self.environment, self.client)?;
        }
        Ok(())
    }
}

impl fmt::Display for Plan<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return write!(f, "{}: nothing to change", self.client);
        }
        let file = self.environment.settings(self.client);
        write!(f, "{}: {}", self.client, file.display())?;
        self.lines
            .iter()
            .try_for_each(|line| write!(f, "\n  {line}"))
    }
}

fn parser(client: Client) -> (fn(&str) -> Option<Document>, &'static str) {
    match client {
        Client::ClaudeCode => (Document::json, "JSON"),
        Client::Codex => (Document::toml, "TOML"),
    }
}

/// A new configuration holding only these settings.
pub(crate) fn render(client: Client, settings: &[Setting]) -> Result<String, Error> {
    let (parse, format) = parser(client);
    let path = PathBuf::from("managed settings");
    let mut document = parse("").ok_or_else(|| Error::Syntax {
        path: path.clone(),
        format,
    })?;
    for setting in settings {
        put(&mut document, setting, &path)?;
    }
    Ok(document.text())
}

fn put(document: &mut Document, setting: &Setting, file: &Path) -> Result<(), Error> {
    document
        .set(&setting.path, &setting.value)
        .map_err(|_| Error::Shape {
            path: file.to_owned(),
            setting: setting.path.join("."),
        })
}

/// The settings wanted for a connection, and the content of the key file.
pub(crate) fn wanted(
    client: Client,
    environment: &Environment,
    connection: &Connection,
) -> (Vec<Setting>, Option<String>) {
    let file = environment.key_file(client).to_string_lossy().into_owned();
    match client {
        Client::ClaudeCode => (
            claude::settings(connection, &claude::read_command(&file)),
            claude::secret(connection),
        ),
        Client::Codex => {
            let chatgpt = codex::signed_in_with_chatgpt(&environment.codex);
            // In personal mode, Codex only reads the key from its own configuration.
            let key = connection
                .key
                .as_ref()
                .filter(|_| connection.mode == Mode::Company);
            (
                codex::settings(connection, &file, chatgpt),
                key.map(|key| key.expose().to_owned()),
            )
        }
    }
}

/// Plans the connection of a client. Running it again with other values replaces the first setup,
/// and the backup remains the configuration from before TokenVeil.
pub fn setup<'a>(
    client: Client,
    environment: &'a Environment,
    connection: &Connection,
) -> Result<Plan<'a>, Error> {
    let file = environment.settings(client);
    let (parse, format) = parser(client);
    let syntax = || Error::Syntax {
        path: file.clone(),
        format,
    };
    let current = state::read(&file)?;
    let original = match (State::load(environment, client)?, &current) {
        (Some(state), Some(current)) => state.undo(current, parse).ok_or_else(syntax)?,
        (_, current) => current.clone(),
    };

    let mut document = parse(original.as_ref().map_or("", |o| &o.text)).ok_or_else(syntax)?;
    let (settings, secret) = wanted(client, environment, connection);
    let mut lines = Vec::new();
    let mut changes = Vec::new();
    for setting in &settings {
        let before = document.get(&setting.path);
        put(&mut document, setting, &file)?;
        let shown = if setting.secret {
            "(your key)".to_owned()
        } else {
            setting.value.to_string()
        };
        let verb = match &before {
            Some(before) if *before == setting.value => "keep",
            Some(_) => "replace",
            None => "add",
        };
        let name = setting.path.join(".");
        lines.push(format!("{verb} {name} = {shown}  ({})", setting.why));
        changes.push(Change {
            path: setting.path.iter().map(|&name| name.to_owned()).collect(),
            before,
            after: setting.value.clone(),
        });
    }

    let holds_key = settings.iter().any(|setting| setting.secret);
    if holds_key {
        lines.push("permissions: readable by you only, because it now holds your key".to_owned());
        if Environment::is_in_git(&file) {
            lines.push("WARNING: this file is in a git repository, do not commit it".to_owned());
        }
    }
    if secret.is_some() {
        let path = environment.key_file(client);
        lines.push(format!("write {} (your key)", path.display()));
    }
    let text = document.text();
    let mode = match &original {
        _ if holds_key => 0o600,
        Some(original) => original.mode,
        None => 0o600,
    };
    let key_now = state::read(&environment.key_file(client))?;
    let same_key = match (&key_now, &secret) {
        (Some(now), Some(wanted)) => now.text == *wanted && now.mode == 0o600,
        (None, None) => true,
        _ => false,
    };
    let same_file = current
        .as_ref()
        .is_some_and(|current| current.text == text && current.mode == mode);
    Ok(Plan {
        environment,
        client,
        lines,
        target: (!same_file).then(|| {
            Some(Original {
                text: text.clone(),
                mode,
            })
        }),
        key: (!same_key).then_some(secret),
        state: Some(State {
            original,
            written: text,
            changes,
        }),
    })
}

/// Plans the return to the configuration from before [`setup`].
pub fn uninstall(client: Client, environment: &Environment) -> Result<Plan<'_>, Error> {
    let file = environment.settings(client);
    let (parse, format) = parser(client);
    let mut plan = Plan {
        environment,
        client,
        lines: Vec::new(),
        target: None,
        key: state::read(&environment.key_file(client))?.map(|_| None),
        state: None,
    };
    if plan.key.is_some() {
        let path = environment.key_file(client);
        plan.lines.push(format!("delete {}", path.display()));
    }
    let Some(state) = State::load(environment, client)? else {
        return Ok(plan);
    };
    let Some(current) = state::read(&file)? else {
        return Ok(plan);
    };
    let before = state
        .undo(&current, parse)
        .ok_or(Error::Syntax { path: file, format })?;
    plan.lines.insert(
        0,
        match &before {
            None => "delete this file, which did not exist before".to_owned(),
            Some(_) if current.text == state.written => "restore the original file".to_owned(),
            Some(_) => "undo the TokenVeil settings, keep your later changes".to_owned(),
        },
    );
    plan.target = Some(before);
    Ok(plan)
}
