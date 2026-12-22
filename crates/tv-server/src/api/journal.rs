//! Audit trail and activity.

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use tv_core::Activity;

use crate::error::ApiResult;
use crate::json::Filter;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{AuditEntry, ANONYMIZE};

pub fn routes() -> Vec<Route> {
    vec![
        route(Method::GET, "/api/admin/audit-log", Access::Admin, audit),
        route(
            Method::GET,
            "/api/admin/activity",
            Access::Admin,
            all_activity,
        ),
        route(Method::GET, "/api/activity", Access::User, own_activity),
    ]
}

#[derive(Deserialize)]
struct Selection {
    #[serde(default = "default_limit")]
    limit: u32,
    /// Name of an event, or `all`. Masked texts by default.
    event: Option<String>,
}

fn default_limit() -> u32 {
    200
}

impl Selection {
    fn limit(&self) -> u32 {
        self.limit.clamp(1, 1000)
    }
}

async fn audit(
    State(state): State<ServerState>,
    Filter(selection): Filter<Selection>,
) -> ApiResult<Json<Vec<AuditEntry>>> {
    let entries = state
        .run(move |store| {
            let event = match selection.event.as_deref() {
                Some("all") => None,
                other => Some(other.unwrap_or(ANONYMIZE)),
            };
            store.audit_log(event, selection.limit())
        })
        .await?;
    Ok(Json(entries))
}

async fn all_activity(
    State(state): State<ServerState>,
    Filter(selection): Filter<Selection>,
) -> ApiResult<Json<Vec<Activity>>> {
    let activity = state
        .run(move |store| store.activity(None, selection.limit()))
        .await?;
    Ok(Json(activity))
}

async fn own_activity(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Filter(selection): Filter<Selection>,
) -> ApiResult<Json<Vec<Activity>>> {
    let activity = state
        .run(move |store| store.activity(Some(&user.username), selection.limit()))
        .await?;
    Ok(Json(activity))
}
