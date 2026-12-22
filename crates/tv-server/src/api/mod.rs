//! HTTP routes, one module per subject.

pub mod accounts;
pub mod chat_files;
pub mod connect;
pub mod connections;
pub mod connectors;
pub mod conversations;
pub mod directory;
pub mod entities;
pub mod extension;
pub mod features;
pub mod gateway;
pub mod health;
pub mod journal;
pub mod keys;
pub mod knowledge;
pub mod members;
pub mod memory;
pub mod preferences;
pub mod projects;
pub mod session;
pub mod setup;
pub mod share_files;
pub mod shares;
pub mod sso;
pub mod term_lists;
pub mod terms;
pub mod tools;
pub mod users;
pub mod v1;

use axum::Json;
use serde_json::{json, Value};

use crate::error::ApiResult;
use crate::state::ServerState;
use crate::store::{AuditEvent, DbError, Store, User};

/// Shown in place of a stored secret. A form that sends it back keeps the
/// secret.
pub const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// Answer of the routes that have nothing to say.
pub type Done = ApiResult<Json<Value>>;

pub fn done() -> Done {
    Ok(Json(json!({ "ok": true })))
}

/// Whether a change took place, for the audit log.
pub trait Outcome {
    fn took_place(&self) -> bool {
        true
    }
}

impl Outcome for () {}
impl Outcome for i64 {}
impl Outcome for usize {}
impl Outcome for (i64, String) {}
impl<T> Outcome for Vec<T> {}

/// What the change was about was found, or not.
impl Outcome for bool {
    fn took_place(&self) -> bool {
        *self
    }
}

impl<T> Outcome for Option<T> {
    fn took_place(&self) -> bool {
        self.is_some()
    }
}

impl<T, E> Outcome for Result<T, E> {
    fn took_place(&self) -> bool {
        self.is_ok()
    }
}

/// Runs a change on behalf of `user` and records it in the audit log. A
/// change that was refused is recorded with `.refused` after its name.
pub async fn audited<T: Outcome + Send + 'static>(
    state: &ServerState,
    user: &User,
    event: &'static str,
    target: Option<String>,
    change: impl FnOnce(&Store, &str) -> Result<T, DbError> + Send + 'static,
) -> ApiResult<T> {
    let username = user.username.clone();
    state
        .run(move |store| {
            let result = change(store, &username)?;
            let refused = format!("{event}.refused");
            let event = if result.took_place() { event } else { &refused };
            store.audit(&AuditEvent {
                username: &username,
                event,
                target: target.as_deref(),
            })?;
            Ok(result)
        })
        .await
}
