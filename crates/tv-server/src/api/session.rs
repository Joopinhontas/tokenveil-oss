use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{audited, done, Done};
use crate::auth::{password, session, sign_in};
use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::origin::Origin;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{AuditEvent, Source};

/// Event of a refused sign-in. Without a name when nobody is known.
pub const REFUSED: &str = "session.open.refused";

pub fn routes() -> Vec<Route> {
    vec![
        route(Method::POST, "/api/login", Access::Public, login),
        route(Method::POST, "/api/logout", Access::Public, logout),
        route(
            Method::POST,
            "/api/account/password",
            Access::User,
            change_password,
        ),
    ]
}

/// An answer that also sets the session cookie.
pub type WithCookie = ([(header::HeaderName, HeaderValue); 1], Json<Value>);

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

async fn login(
    State(state): State<ServerState>,
    origin: Origin,
    Body(payload): Body<Credentials>,
) -> ApiResult<WithCookie> {
    let username = payload.username.trim().to_owned();
    let limits = state.limits();
    let account = username.to_lowercase();
    limits
        .login_per_address
        .attempt(&origin.address.to_string())
        .and_then(|()| limits.login_per_account.attempt(&account))
        .map_err(ApiError::too_many_requests)?;
    let user = match sign_in(&state, &username, &payload.password).await {
        Ok(Some(user)) => user,
        // The directory or the database does not answer: nobody was refused.
        Err(error) if error.code() != "not_in_group" => return Err(error),
        refused => {
            let error = refused.err().unwrap_or_else(ApiError::wrong_credentials);
            tracing::warn!(address = %origin.address, "sign-in refused");
            record_refusal(&state, username, error.code()).await?;
            return Err(error);
        }
    };
    limits.login_per_account.clear(&account);
    let cookie = session::open(&state, &user, &origin).await?;
    let name = user.username.clone();
    state
        .run(move |store| {
            store.audit(&AuditEvent {
                username: &name,
                event: "session.open",
                target: None,
            })
        })
        .await?;
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "username": user.username })),
    ))
}

/// Writes a refused sign-in in the audit log. The name is kept only when it is
/// an account: people type their password there by mistake.
async fn record_refusal(state: &ServerState, typed: String, why: &'static str) -> ApiResult<()> {
    state
        .run(move |store| {
            let account = store.user(&typed)?.map(|user| user.username);
            store.audit(&AuditEvent {
                username: account.as_deref().unwrap_or_default(),
                event: REFUSED,
                target: Some(why),
            })
        })
        .await
}

async fn logout(
    State(state): State<ServerState>,
    origin: Origin,
    headers: HeaderMap,
) -> ApiResult<WithCookie> {
    let cookie = session::close(&state, &headers, &origin).await?;
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))))
}

#[derive(Deserialize)]
struct PasswordChange {
    current_password: String,
    new_password: String,
}

/// Also closes every session of the user, this one included.
async fn change_password(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<PasswordChange>,
) -> Done {
    if user.source != Source::Local {
        return Err(ApiError::bad_request(
            "external_account",
            "Your password is managed by your company, not by this application.",
        ));
    }
    let account = user.username.to_lowercase();
    state
        .limits()
        .login_per_account
        .attempt(&account)
        .map_err(ApiError::too_many_requests)?;
    if sign_in(&state, &user.username, &payload.current_password)
        .await?
        .is_none()
    {
        audited(&state, &user, "user.password", None, |_, _| Ok(false)).await?;
        return Err(ApiError::bad_request(
            "wrong_credentials",
            "The current password is wrong.",
        ));
    }
    state.limits().login_per_account.clear(&account);
    password::check_new(&payload.new_password)?;
    let hash = password::hash(&payload.new_password).await?;
    state
        .run(move |store| {
            store.set_password(&user.username, &hash)?;
            store.audit(&AuditEvent {
                username: &user.username,
                event: "user.password",
                target: Some(&user.username),
            })
        })
        .await?;
    done()
}
