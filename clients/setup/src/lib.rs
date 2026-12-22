//! Connects Claude Code and Codex to a TokenVeil gateway, and puts everything back.
//!
//! Every operation first builds a [`Plan`], which can be shown before anything is written:
//!
//! ```no_run
//! # fn main() -> Result<(), tv_clients::Error> {
//! use tv_clients::{setup, Client, Connection, Environment, Mode};
//!
//! let environment = Environment::from_process()?;
//! let connection = Connection::new("http://127.0.0.1:8610", Mode::Local, None)?;
//! let plan = setup(Client::ClaudeCode, &environment, &connection)?;
//! println!("{plan}");
//! plan.apply()?;
//! # Ok(())
//! # }
//! ```
//!
//! The crate never opens a network connection: the caller fetches the [`Offer`].

mod claude;
mod codex;
mod connection;
mod document;
mod environment;
mod plan;
mod script;
mod state;
mod status;

use std::path::PathBuf;

pub use connection::{Connection, Key, Mode, Offer, KEY_HEADER};
pub use environment::{Client, Environment, System};
pub use plan::{setup, uninstall, Plan};
pub use script::{script, Action};
pub use status::{status, Finding, Level, Status};

/// Settings an administrator deploys so that users cannot leave the gateway.
pub mod managed {
    pub use crate::claude::managed as claude_code;
    pub use crate::codex::managed as codex;
}

/// Messages name files and settings, never their values: a configuration may hold credentials.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the home directory is unknown: set {}", if cfg!(windows) { "USERPROFILE" } else { "HOME" })]
    NoHome,
    #[error("invalid gateway address: {0}")]
    Address(&'static str),
    #[error("this mode needs your personal TokenVeil key")]
    MissingKey,
    #[error("a TokenVeil key holds only visible ASCII characters")]
    InvalidKey,
    #[error("your administrator does not allow {mode} mode for {client}")]
    ModeNotAllowed { client: Client, mode: Mode },
    #[error("{client} cannot be used: your administrator allows no mode for it")]
    NoModeAllowed { client: Client },
    #[error("{path} is not valid {format}: fix it first, nothing was changed")]
    Syntax { path: PathBuf, format: &'static str },
    #[error("{path}: `{setting}` has an unexpected type, nothing was changed")]
    Shape { path: PathBuf, setting: String },
    #[error("{path}: {source}")]
    File {
        path: PathBuf,
        source: std::io::Error,
    },
}
