//! Mappings shared between colleagues: whoever signs in and holds the code can
//! restore a text.

use axum::extract::State;
use axum::http::{header, HeaderValue, Method};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tv_core::{Escape, RestorePolicy, Session};

use super::{audited, done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{now, NewShare, Share, User};
use crate::veil::Said;

/// 90 days.
pub const MAX_HOURS: i64 = 24 * 90;
pub const MAX_TITLE_CHARS: usize = 80;

pub fn routes() -> Vec<Route> {
    use Access::User;
    let base = "/api/mapping-share";
    vec![
        route(Method::GET, base, User, list),
        route(Method::POST, base, User, create),
        route(
            Method::POST,
            "/api/mapping-share/translate",
            User,
            translate,
        ),
        route(
            Method::POST,
            "/api/mapping-share/{code}/revoke",
            User,
            revoke,
        ),
        route(Method::DELETE, "/api/mapping-share/{code}", User, delete),
        route(
            Method::GET,
            "/api/mapping-share/{code}/export",
            User,
            export,
        ),
    ]
}

pub struct Masked {
    pub code: String,
    pub text: String,
    pub detected: Value,
}

/// Share of this user that is still valid.
pub async fn usable(state: &ServerState, user: &User, code: &str) -> ApiResult<Share> {
    let (owner, code) = (user.username.clone(), code.to_owned());
    state
        .run(move |store| store.share(&owner, &code))
        .await?
        .filter(|share| share.status == "active")
        .ok_or_else(ApiError::not_found)
}

/// Masks a text with the mapping of a share of this user: a value that it
/// knows already keeps its token.
pub async fn add_text(
    state: &ServerState,
    user: &User,
    said: Said,
    code: String,
) -> ApiResult<Masked> {
    let findings = state.find_sensitive(&user.username, vec![said]).await?;
    let username = user.username.clone();
    state
        .run(move |store| {
            let masked =
                store.extend_share(
                    &username,
                    &code,
                    |session| Ok(findings.mask_alone(session)?),
                )?;
            let Some(masked) = masked else {
                return Ok(None);
            };
            store.audit_masking(&username, None, &masked.counts)?;
            Ok(Some(Masked {
                code,
                text: masked.text,
                detected: json!(masked.counts),
            }))
        })
        .await?
        .ok_or_else(ApiError::not_found)
}

/// Whom a new mapping answers to.
#[derive(Clone, Copy)]
pub enum Readers {
    /// Whoever signs in and holds the code. The owner may also take the
    /// mapping out when `export_allowed`.
    Colleagues { export_allowed: bool },
    /// The account that opened it, and nobody else.
    Owner,
}

/// Masks a text and stores its mapping behind a new code.
pub async fn open(
    state: &ServerState,
    user: &User,
    said: Said,
    title: Option<String>,
    expires_at: Option<f64>,
    readers: Readers,
) -> ApiResult<Masked> {
    let (export_allowed, owner_only) = match readers {
        Readers::Colleagues { export_allowed } => (export_allowed, false),
        Readers::Owner => (false, true),
    };
    let findings = state.find_sensitive(&user.username, vec![said]).await?;
    let username = user.username.clone();
    state
        .run(move |store| {
            let mut session = Session::new();
            let masked = findings.mask_alone(&mut session)?;
            let code = store.create_share(
                &username,
                &NewShare {
                    title: title.as_deref(),
                    session: &session,
                    preview: &masked.text,
                    expires_at,
                    export_allowed,
                    files: &[],
                    owner_only,
                },
            )?;
            store.audit_masking(&username, None, &masked.counts)?;
            Ok(Masked {
                code,
                text: masked.text,
                detected: json!(masked.counts),
            })
        })
        .await
}

pub fn clean_title(title: Option<String>) -> Option<String> {
    title
        .map(|title| title.trim().chars().take(MAX_TITLE_CHARS).collect())
        .filter(|title: &String| !title.is_empty())
}

#[derive(Deserialize)]
struct NewMapping {
    content: String,
    /// What the text answers, if anything: context for the analysis, neither
    /// stored nor sent back.
    #[serde(default)]
    previous: String,
    /// Goes on with the mapping of this share instead of a new one. The
    /// settings below are then the ones it has.
    share_code: Option<String>,
    title: Option<String>,
    #[serde(default = "one_day")]
    expires_in_hours: Option<i64>,
    #[serde(default)]
    export_allowed: bool,
}

pub fn one_day() -> Option<i64> {
    Some(24)
}

pub fn expiry(hours: Option<i64>) -> Option<f64> {
    let hours = u32::try_from(hours?.clamp(1, MAX_HOURS)).unwrap_or(1);
    Some(now() + f64::from(hours) * 3600.0)
}

async fn create(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<NewMapping>,
) -> ApiResult<Json<Value>> {
    let said = Said::after(&payload.previous, payload.content);
    if let Some(code) = payload.share_code {
        let share = usable(&state, &user, &code).await?;
        let masked = add_text(&state, &user, said, code).await?;
        return Ok(Json(json!({
            "share_code": masked.code,
            "anonymized": masked.text,
            "title": share.title,
            "expires_at": share.expires_at,
            "export_allowed": share.export_allowed,
        })));
    }
    let title = clean_title(payload.title);
    let expires_at = expiry(payload.expires_in_hours);
    let allowed = payload.export_allowed;
    let readers = Readers::Colleagues {
        export_allowed: allowed,
    };
    let masked = open(&state, &user, said, title.clone(), expires_at, readers).await?;
    Ok(Json(json!({
        "share_code": masked.code,
        "anonymized": masked.text,
        "title": title,
        "expires_at": expires_at,
        "export_allowed": allowed,
    })))
}

async fn list(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Vec<Share>>> {
    let shares = state.run(move |store| store.shares(&user.username)).await?;
    Ok(Json(shares))
}

#[derive(Deserialize)]
struct Translate {
    share_code: String,
    text: String,
}

/// Start of a code: enough to find it in a list, useless to restore a text.
fn short(code: &str) -> String {
    code.chars().take(8).collect()
}

/// Real values behind a valid code, for this user. Every use is audited.
pub async fn unlock(
    state: &ServerState,
    user: &User,
    event: &'static str,
    code: String,
) -> ApiResult<Option<Session>> {
    let username = user.username.clone();
    state
        .run(move |store| {
            let session = store.use_share(&code, &username)?;
            if session.is_some() {
                store.audit(&crate::store::AuditEvent {
                    username: &username,
                    event,
                    target: Some(&short(&code)),
                })?;
            }
            Ok(session)
        })
        .await
}

async fn translate(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Translate>,
) -> ApiResult<Json<Value>> {
    let session = unlock(&state, &user, "share.use", payload.share_code)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let restored = session.restore(&payload.text, Escape::None, &RestorePolicy::everything());
    Ok(Json(json!({ "text": restored.text })))
}

async fn revoke(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(code): Param<String>,
) -> Done {
    let target = Some(short(&code));
    let found = audited(&state, &user, "share.revoke", target, move |store, user| {
        store.revoke_share(user, &code)
    })
    .await?;
    if found {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(code): Param<String>,
) -> Done {
    let target = Some(short(&code));
    let found = audited(&state, &user, "share.delete", target, move |store, user| {
        store.delete_share(user, &code)
    })
    .await?;
    if found {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

/// The mapping in clear, for its owner and only when it was created for that.
async fn export(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(code): Param<String>,
) -> ApiResult<Response> {
    let (owner, wanted) = (user.username.clone(), code.clone());
    let allowed = state
        .run(move |store| store.share(&owner, &wanted))
        .await?
        .is_some_and(|share| share.export_allowed);
    if !allowed {
        return Err(ApiError::not_found());
    }
    let name = format!(
        "attachment; filename=\"tokenveil_mapping_{}.json\"",
        short(&code)
    );
    let session = unlock(&state, &user, "share.export", code)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let body = serde_json::to_string_pretty(&readable(&session).map_err(ApiError::internal)?)
        .map_err(ApiError::internal)?;
    let name = HeaderValue::from_str(&name).map_err(ApiError::internal)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (header::CONTENT_DISPOSITION, name),
        ],
        body,
    )
        .into_response())
}

/// Both directions of a mapping.
pub fn readable(session: &Session) -> serde_json::Result<Value> {
    let state = serde_json::to_value(session)?;
    let mut to_token = Map::new();
    let mut to_value = Map::new();
    for entry in state["entries"].as_array().into_iter().flatten() {
        let (Some(value), Some(entity)) = (entry["value"].as_str(), entry["entity"].as_str())
        else {
            continue;
        };
        let token = format!("<{entity}_{}>", entry["number"]);
        to_token.insert(value.to_owned(), json!(token));
        to_value.insert(token, json!(value));
    }
    Ok(json!({ "value_to_token": to_token, "token_to_value": to_value }))
}
