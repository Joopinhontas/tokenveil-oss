use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::Error;

pub(crate) const KEY_FILE: &str = "tokenveil.key";

/// A coding agent that can be connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Client {
    ClaudeCode,
    Codex,
}

impl Client {
    /// Name used on the command line.
    pub fn id(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
        }
    }
}

impl fmt::Display for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        })
    }
}

/// The workstations that a file or a script is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// macOS and Linux.
    Unix,
    Windows,
}

impl System {
    /// The one this program runs on.
    pub(crate) const HERE: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Unix
    };
}

/// Where the files are, and which variables the clients will see.
pub struct Environment {
    pub(crate) claude: PathBuf,
    pub(crate) codex: PathBuf,
    pub(crate) project: Option<PathBuf>,
    pub(crate) managed_claude: PathBuf,
    variables: HashMap<String, OsString>,
}

impl Environment {
    pub fn from_process() -> Result<Self, Error> {
        let variables = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
            .collect();
        Self::new(variables, std::env::current_dir().ok())
    }

    /// `project` is the directory whose own client settings are checked by [`crate::status`].
    pub fn new(
        variables: HashMap<String, OsString>,
        project: Option<PathBuf>,
    ) -> Result<Self, Error> {
        let directory = |name: &str| {
            variables
                .get(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = match System::HERE {
            System::Unix => directory("HOME"),
            System::Windows => directory("USERPROFILE"),
        };
        let home = home.ok_or(Error::NoHome)?;
        let managed_claude = if cfg!(target_os = "macos") {
            "/Library/Application Support/ClaudeCode/managed-settings.json"
        } else if cfg!(windows) {
            r"C:\Program Files\ClaudeCode\managed-settings.json"
        } else {
            "/etc/claude-code/managed-settings.json"
        };
        Ok(Self {
            claude: directory("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            codex: directory("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            project,
            managed_claude: managed_claude.into(),
            variables,
        })
    }

    /// True when the variable is set to something.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.variables
            .get(name)
            .is_some_and(|value| !value.is_empty())
    }

    fn directory(&self, client: Client) -> &Path {
        match client {
            Client::ClaudeCode => &self.claude,
            Client::Codex => &self.codex,
        }
    }

    /// The configuration file of a client. Follows symbolic links, common for dotfiles.
    pub(crate) fn settings(&self, client: Client) -> PathBuf {
        let path = self.directory(client).join(match client {
            Client::ClaudeCode => "settings.json",
            Client::Codex => "config.toml",
        });
        let Ok(real) = path.canonicalize() else {
            return path;
        };
        // Windows answers `\\?\C:\...`, which people do not recognise.
        match real.to_str().and_then(|real| real.strip_prefix(r"\\?\")) {
            Some(short) if !short.starts_with("UNC") => short.into(),
            _ => real,
        }
    }

    /// Next to the client's own credentials, so that each configuration directory stands alone.
    pub(crate) fn key_file(&self, client: Client) -> PathBuf {
        self.directory(client).join(KEY_FILE)
    }

    pub(crate) fn state_file(&self, client: Client) -> PathBuf {
        self.directory(client).join("tokenveil-backup.json")
    }

    pub(crate) fn is_in_git(path: &Path) -> bool {
        path.ancestors().any(|parent| parent.join(".git").exists())
    }
}
