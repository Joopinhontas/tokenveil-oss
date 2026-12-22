//! Company server: HTTP API, encrypted storage, accounts, administration.
//!
//! The binary opens a [`ServerState`], prints [`ServerState::setup_code`] when
//! there is one, and serves [`router`] with
//! `into_make_service_with_connect_info::<SocketAddr>()`.

mod access;
mod ai;
mod api;
mod attached;
mod auth;
mod chat;
mod connection;
mod connectors;
mod crypto;
mod csv;
mod draft;
mod error;
mod files;
mod follow;
mod health;
mod json;
mod live;
mod memory;
mod origin;
mod ports;
mod projects;
mod protected;
mod reply;
mod routes;
mod settings;
mod state;
mod store;
mod tls;
mod tools;
mod turns;
mod veil;
mod web;

pub use ai::Connector;
pub use connection::Connection;
pub use health::{Check, CheckState};
pub use routes::{route_list, router, Access};
pub use settings::{FirstAdmin, ImposedSettings, LdapSettings, OidcSettings, Secret};
pub use state::{ServerOptions, ServerState, StartError};
/// What the browsers need to run code: see [`ServerOptions::python`].
pub use tools::python::Python;
/// Isolated reader of files: see [`ServerOptions::reader`].
pub use tv_docs::{run_worker, Worker};

pub use store::{rotate_master_key, DbError, DirectoryLock, BACKUPS, DATABASE, MASTER_KEY};
