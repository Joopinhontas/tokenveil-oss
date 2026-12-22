//! Public API: masking for other applications, with an API key.

use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tv_core::{Escape, RestorePolicy};

use super::shares::{clean_title, expiry, open, unlock, Readers, MAX_HOURS, MAX_TITLE_CHARS};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::veil::Said;

const MAX_MASK_CHARS: usize = 100_000;
const MAX_RESTORE_CHARS: usize = 500_000;

pub fn routes() -> Vec<Route> {
    use Access::ApiKey;
    let session = "/api/v1/sessions/{session_id}";
    vec![
        route(Method::POST, "/api/v1/anonymize", ApiKey, anonymize),
        route(Method::POST, "/api/v1/deanonymize", ApiKey, deanonymize),
        route(Method::GET, session, ApiKey, status),
        route(Method::DELETE, session, ApiKey, delete),
    ]
}

#[derive(Deserialize)]
struct Anonymize {
    text: String,
    /// What the text answers, if anything: context for the analysis, neither
    /// stored nor sent back.
    #[serde(default)]
    previous: String,
    #[serde(default = "one_day")]
    expires_in_hours: Option<i64>,
    title: Option<String>,
}

fn one_day() -> Option<i64> {
    Some(24)
}

async fn anonymize(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Anonymize>,
) -> ApiResult<Json<Value>> {
    if payload.text.is_empty() || payload.text.chars().count() > MAX_MASK_CHARS {
        return Err(ApiError::invalid_body(
            "text must have 1 to 100000 characters",
        ));
    }
    if payload
        .expires_in_hours
        .is_some_and(|hours| !(1..=MAX_HOURS).contains(&hours))
    {
        return Err(ApiError::invalid_body(
            "expires_in_hours must be between 1 and 2160, or null",
        ));
    }
    if payload
        .title
        .as_ref()
        .is_some_and(|title| title.chars().count() > MAX_TITLE_CHARS)
    {
        return Err(ApiError::invalid_body(
            "title must have at most 80 characters",
        ));
    }
    let expires_at = expiry(payload.expires_in_hours);
    let title = clean_title(payload.title);
    let said = Said::after(&payload.previous, payload.text);
    let masked = open(&state, &user, said, title, expires_at, Readers::Owner).await?;
    Ok(Json(json!({
        "session_id": masked.code,
        "anonymized_text": masked.text,
        "detected": masked.detected,
        "expires_at": expires_at,
    })))
}

#[derive(Deserialize)]
struct Deanonymize {
    session_id: String,
    text: String,
}

/// Unlike a share, a session only answers to the account that opened it.
async fn deanonymize(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Deanonymize>,
) -> ApiResult<Json<Value>> {
    if payload.text.chars().count() > MAX_RESTORE_CHARS {
        return Err(ApiError::invalid_body(
            "text must have at most 500000 characters",
        ));
    }
    let (owner, code) = (user.username.clone(), payload.session_id.clone());
    state
        .run(move |store| store.share(&owner, &code))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let session = unlock(&state, &user, "session.restore", payload.session_id)
        .await?
        .ok_or_else(|| ApiError::gone("The session is expired or revoked."))?;
    let restored = session.restore(&payload.text, Escape::None, &RestorePolicy::everything());
    Ok(Json(json!({ "text": restored.text })))
}

async fn status(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(code): Param<String>,
) -> ApiResult<Json<Value>> {
    let share = state
        .run(move |store| store.share(&user.username, &code))
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(json!({
        "session_id": share.share_code,
        "title": share.title,
        "status": share.status,
        "created_at": share.created_at,
        "expires_at": share.expires_at,
        "uses": share.uses,
        "last_used_at": share.last_used_at,
    })))
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(code): Param<String>,
) -> ApiResult<StatusCode> {
    let deleted = state
        .run(move |store| store.delete_share(&user.username, &code))
        .await?;
    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}
