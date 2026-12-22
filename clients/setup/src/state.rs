//! What is needed to put a configuration back: the original bytes, and the previous value of
//! every setting we own.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::document::Document;
use crate::{Client, Environment, Error};

/// One setting we wrote.
#[derive(Serialize, Deserialize)]
pub(crate) struct Change {
    pub(crate) path: Vec<String>,
    pub(crate) before: Option<Value>,
    pub(crate) after: Value,
}

/// Kept in a file readable by its owner only: a configuration may hold credentials.
#[derive(Serialize, Deserialize)]
pub(crate) struct State {
    /// `None` when there was no file.
    pub(crate) original: Option<Original>,
    pub(crate) written: String,
    pub(crate) changes: Vec<Change>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Original {
    pub(crate) text: String,
    pub(crate) mode: u32,
}

impl State {
    pub(crate) fn load(environment: &Environment, client: Client) -> Result<Option<Self>, Error> {
        let path = environment.state_file(client);
        let Some(original) = read(&path)? else {
            return Ok(None);
        };
        serde_json::from_str(&original.text)
            .map(Some)
            .map_err(|_| Error::Syntax {
                path,
                format: "TokenVeil state",
            })
    }

    pub(crate) fn save(&self, environment: &Environment, client: Client) -> Result<(), Error> {
        let path = environment.state_file(client);
        let text = serde_json::to_string(self).map_err(|error| Error::File {
            path: path.clone(),
            source: error.into(),
        })?;
        write(&path, &text, 0o600)
    }

    pub(crate) fn delete(environment: &Environment, client: Client) -> Result<(), Error> {
        delete(&environment.state_file(client))
    }

    /// The configuration as it would be without us. `None` means no file.
    ///
    /// If nobody touched it since, these are the original bytes. Otherwise only our own settings
    /// are undone, and those changed since by someone else are kept.
    pub(crate) fn undo(
        &self,
        current: &Original,
        parse: fn(&str) -> Option<Document>,
    ) -> Option<Option<Original>> {
        if current.text == self.written {
            return Some(self.original.clone());
        }
        let mut document = parse(&current.text)?;
        for change in self.changes.iter().rev() {
            let path: Vec<&str> = change.path.iter().map(String::as_str).collect();
            if document.get(&path).as_ref() != Some(&change.after) {
                continue;
            }
            match &change.before {
                // The table exists: this setting was read from it.
                Some(before) => document.set(&path, before).ok()?,
                None => document.remove(&path),
            }
        }
        let mode = self.original.as_ref().map_or(current.mode, |o| o.mode);
        Some(Some(Original {
            text: document.text(),
            mode,
        }))
    }
}

pub(crate) fn read(path: &Path) -> Result<Option<Original>, Error> {
    let failed = |source| Error::File {
        path: path.to_owned(),
        source,
    };
    match fs::read_to_string(path) {
        Ok(text) => {
            let mode = mode(&fs::metadata(path).map_err(failed)?);
            Ok(Some(Original { text, mode }))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

#[cfg(unix)]
fn mode(file: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    file.permissions().mode() & 0o7777
}

#[cfg(unix)]
fn set_mode(file: &File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(unix)]
fn private_directory() -> DirBuilder {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    builder
}

#[cfg(unix)]
fn private_file() -> OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.mode(0o600);
    options
}

// Windows: the files are in the personal folder of the user, whose access rights
// they inherit. Only that person, the system and the administrators read them.

#[cfg(windows)]
fn mode(_: &fs::Metadata) -> u32 {
    0
}

#[cfg(windows)]
fn set_mode(_: &File, _: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(windows)]
fn private_directory() -> DirBuilder {
    DirBuilder::new()
}

#[cfg(windows)]
fn private_file() -> OpenOptions {
    OpenOptions::new()
}

/// Replaces a file in one step, so that a crash leaves either the old or the new one.
pub(crate) fn write(path: &Path, text: &str, mode: u32) -> Result<(), Error> {
    let attempt = || {
        let directory = path.parent().unwrap_or(Path::new("."));
        if !directory.exists() {
            private_directory().recursive(true).create(directory)?;
        }
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(format!(".tokenveil-{}", std::process::id()));
        let temporary = directory.join(name);
        let mut file = private_file()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let written = file
            .write_all(text.as_bytes())
            .and_then(|()| set_mode(&file, mode))
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&temporary, path));
        if written.is_err() {
            // Best effort: the first error is the one worth reporting.
            let _ = fs::remove_file(&temporary);
        }
        written
    };
    attempt().map_err(|source| Error::File {
        path: path.to_owned(),
        source,
    })
}

pub(crate) fn delete(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(source) if source.kind() != io::ErrorKind::NotFound => Err(Error::File {
            path: path.to_owned(),
            source,
        }),
        _ => Ok(()),
    }
}
