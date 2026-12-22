//! Session cookie.

use axum::http::{header, HeaderMap, HeaderValue};

use crate::crypto::token_digest;
use crate::error::{ApiError, ApiResult};
use crate::origin::Origin;
use crate::state::ServerState;
use crate::store::{Opening, Source, User};

const COOKIE: &str = "tokenveil_session";
const DAY: u32 = 86_400;

/// Opens a session after a password, and returns the cookie that carries it.
/// Local sessions last a month. Directory users sign in again every working
/// day, and lose their session earlier when the directory says so.
pub async fn open(state: &ServerState, user: &User, origin: &Origin) -> ApiResult<HeaderValue> {
    let seconds = match user.source {
        Source::Local => 30 * DAY,
        Source::Ldap | Source::Oidc => DAY / 2,
    };
    let opening = Opening {
        lifetime: f64::from(seconds),
        ..Opening::default()
    };
    start(state, user, opening, origin).await
}

/// The same after a sign-in with SSO. The provider can close an account
/// without telling us, so the session is short, also that of a local account.
/// `theirs` is the name that the provider gives to its own session.
pub async fn open_sso(
    state: &ServerState,
    user: &User,
    theirs: Option<&str>,
    origin: &Origin,
) -> ApiResult<HeaderValue> {
    let opening = Opening {
        lifetime: state.store().trust().sso_session,
        sso: true,
        sso_session: theirs.map(token_digest),
    };
    start(state, user, opening, origin).await
}

async fn start(
    state: &ServerState,
    user: &User,
    opening: Opening,
    origin: &Origin,
) -> ApiResult<HeaderValue> {
    let seconds = opening.lifetime as u32;
    let username = user.username.clone();
    let token = state
        .run(move |store| store.open_web_session(&username, &opening))
        .await?;
    cookie(&token, seconds, origin)
}

/// Closes the session of the request and returns a cookie that erases it.
pub async fn close(
    state: &ServerState,
    headers: &HeaderMap,
    origin: &Origin,
) -> ApiResult<HeaderValue> {
    if let Some(token) = token(headers) {
        state
            .run(move |store| store.close_web_session(&token))
            .await?;
    }
    cookie("", 0, origin)
}

pub async fn current_user(state: &ServerState, headers: &HeaderMap) -> ApiResult<Option<User>> {
    match token(headers) {
        Some(token) => state.run(move |store| store.web_session_user(&token)).await,
        None => Ok(None),
    }
}

/// Session of a request, to check again while its answer is being written.
pub fn token(headers: &HeaderMap) -> Option<String> {
    cookie_value(headers, COOKIE)
}

pub fn cookie_value(headers: &HeaderMap, wanted: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, value)| *name == wanted && !value.is_empty())
        .map(|(_, value)| value.to_owned())
}

fn cookie(token: &str, seconds: u32, origin: &Origin) -> ApiResult<HeaderValue> {
    let secure = if origin.https { "; Secure" } else { "" };
    let text =
        format!("{COOKIE}={token}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Lax{secure}");
    HeaderValue::from_str(&text).map_err(ApiError::internal)
}
