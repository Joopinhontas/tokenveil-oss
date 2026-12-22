use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::audited;
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{now, ApiKey};

const MAX_LABEL_CHARS: usize = 80;
const MAX_DAYS: u32 = 3650;

pub fn routes() -> Vec<Route> {
    use Access::User;
    vec![
        route(Method::GET, "/api/keys", User, list),
        route(Method::POST, "/api/keys", User, create),
        route(Method::DELETE, "/api/keys/{id}", User, delete),
    ]
}

async fn list(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Vec<ApiKey>>> {
    let keys = state
        .run(move |store| store.api_keys(&user.username))
        .await?;
    Ok(Json(keys))
}

/// What the key is meant for. Both give the same rights.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Api,
    Extension,
}

#[derive(Deserialize)]
struct NewKey {
    #[serde(default = "default_label")]
    label: String,
    expires_in_days: Option<i64>,
    #[serde(default)]
    kind: Kind,
}

fn default_label() -> String {
    "API key".into()
}

/// The only answer that contains the key.
async fn create(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<NewKey>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if payload.label.chars().count() > MAX_LABEL_CHARS {
        return Err(ApiError::invalid_body("the label is too long"));
    }
    let days = payload
        .expires_in_days
        .filter(|days| *days > 0)
        .map(|days| u32::try_from(days).unwrap_or(MAX_DAYS).min(MAX_DAYS));
    let expires_at = days.map(|days| now() + f64::from(days) * 86_400.0);
    let kind = match payload.kind {
        Kind::Api => "api",
        Kind::Extension => "extension",
    };
    let label = payload.label.clone();
    let (id, key) = audited(&state, &user, "key.create", None, move |store, user| {
        store.create_api_key(user, &label, kind, expires_at)
    })
    .await?;
    let answer = json!({
        "id": id,
        "key": key,
        "label": payload.label,
        "expires_in_days": days,
        "kind": payload.kind,
    });
    Ok((StatusCode::CREATED, Json(answer)))
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<StatusCode> {
    let target = Some(id.to_string());
    let deleted = audited(&state, &user, "key.delete", target, move |store, user| {
        store.delete_api_key(user, id)
    })
    .await?;
    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}
