//! Sign-in methods, single sign-on and its settings.

use axum::extract::rejection::FormRejection;
use axum::extract::{Form, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::connections::locked;
use super::{audited, done, Done, MASK};
use crate::auth::id_token::TokenError;
use crate::auth::oidc::{self, Arrival, Departure, OidcError, Return, Setting, StoredOidc};
use crate::auth::session;
use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::origin::Origin;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::settings::{OidcSettings, Secret};
use crate::state::ServerState;
use crate::store::{AuditEvent, Store};

const CALLBACK: &str = "/api/auth/oidc/callback";
const LOGOUT: &str = "/api/auth/oidc/logout";
const COOKIE: &str = "tokenveil_sso";

pub fn routes() -> Vec<Route> {
    use Access::{Admin, Public, User};
    let config_path = "/api/admin/oidc-config";
    vec![
        route(Method::GET, "/api/auth/methods", Public, methods),
        route(Method::GET, "/api/auth/oidc/start", Public, start),
        route(Method::GET, CALLBACK, Public, callback),
        route(Method::POST, LOGOUT, Public, logout),
        route(Method::POST, "/api/auth/oidc/link", User, link),
        route(Method::GET, config_path, Admin, config),
        route(Method::POST, config_path, Admin, set_config),
        route(Method::POST, "/api/admin/oidc-config/test", Admin, test),
    ]
}

async fn methods(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let oidc = state.oidc().await?;
    let oidc = oidc.map(|settings| json!({ "name": settings.name }));
    Ok(Json(json!({ "password": true, "oidc": oidc })))
}

/// Address to register at the provider.
fn redirect_uri(state: &ServerState, origin: &Origin) -> String {
    match state.public_url() {
        Some(url) => format!("{}{CALLBACK}", url.as_str().trim_end_matches('/')),
        None => {
            let scheme = if origin.https { "https" } else { "http" };
            format!("{scheme}://{}{CALLBACK}", origin.host)
        }
    }
}

fn cookie(value: &str, seconds: u32, origin: &Origin) -> ApiResult<HeaderValue> {
    let secure = if origin.https { "; Secure" } else { "" };
    let text = format!(
        "{COOKIE}={value}; Path={CALLBACK}; Max-Age={seconds}; HttpOnly; SameSite=Lax{secure}"
    );
    HeaderValue::from_str(&text).map_err(ApiError::internal)
}

fn moved(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_owned())]).into_response()
}

/// The browser is in the middle of a navigation: errors go to a page.
fn failed(error: &OidcError) -> Response {
    tracing::warn!(%error, code = error.code(), "single sign-on failed");
    moved(&format!("/login?error={}", error.code()))
}

async fn depart(
    state: &ServerState,
    origin: &Origin,
    link: Option<String>,
) -> Result<Departure, OidcError> {
    let settings = state
        .oidc()
        .await?
        .ok_or(OidcError::Settings(Setting::Off))?;
    let redirect_uri = redirect_uri(state, origin);
    state.sso().start(&settings, redirect_uri, link).await
}

async fn start(State(state): State<ServerState>, origin: Origin) -> ApiResult<Response> {
    Ok(match depart(&state, &origin, None).await {
        Ok(departure) => {
            let mut answer = moved(&departure.url);
            let cookie = cookie(&departure.cookie, 600, &origin)?;
            answer.headers_mut().append(header::SET_COOKIE, cookie);
            answer
        }
        Err(error) => failed(&error),
    })
}

/// Adds an SSO identity to the account of the user. A POST, so that another
/// site cannot start it.
async fn link(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    origin: Origin,
) -> ApiResult<super::session::WithCookie> {
    let departure = depart(&state, &origin, Some(user.username))
        .await
        .map_err(|error| ApiError::unavailable(error.code(), error.to_string()))?;
    Ok((
        [(header::SET_COOKIE, cookie(&departure.cookie, 600, &origin)?)],
        Json(json!({ "url": departure.url })),
    ))
}

async fn callback(
    State(state): State<ServerState>,
    origin: Origin,
    headers: HeaderMap,
    Query(back): Query<Return>,
) -> ApiResult<Response> {
    let browser = session::cookie_value(&headers, COOKIE);
    let mut answer = match oidc::finish(&state, &back, browser.as_deref()).await {
        Ok(Arrival {
            user,
            linked,
            session: theirs,
        }) => {
            let opened = session::open_sso(&state, &user, theirs.as_deref(), &origin).await?;
            let event = if linked {
                "account.link"
            } else {
                "session.open"
            };
            audited(&state, &user, event, None, |_, _| Ok(())).await?;
            let mut answer = moved("/");
            answer.headers_mut().append(header::SET_COOKIE, opened);
            answer
        }
        Err(error) => {
            if error.is_refusal() {
                let why = error.code();
                state
                    .run(move |store| {
                        store.audit(&AuditEvent {
                            username: "",
                            event: super::session::REFUSED,
                            target: Some(why),
                        })
                    })
                    .await?;
            }
            failed(&error)
        }
    };
    let erased = cookie("", 0, &origin)?;
    answer.headers_mut().append(header::SET_COOKIE, erased);
    Ok(answer)
}

#[derive(Deserialize)]
struct Logout {
    logout_token: String,
}

/// Called by the provider, not by a browser.
async fn logout(
    State(state): State<ServerState>,
    form: Result<Form<Logout>, FormRejection>,
) -> Response {
    let ended = match form {
        Ok(Form(form)) => oidc::logout(&state, &form.logout_token).await,
        Err(_) => Err(TokenError::Unreadable.into()),
    };
    let (status, answer) = match ended {
        Ok(_) => (StatusCode::OK, json!({})),
        Err(error) => {
            tracing::warn!(%error, code = error.code(), "a logout by the provider was refused");
            let status = match error {
                OidcError::Unavailable(_) | OidcError::Internal(_) => {
                    StatusCode::SERVICE_UNAVAILABLE
                }
                _ => StatusCode::BAD_REQUEST,
            };
            (status, json!({ "error": "invalid_request" }))
        }
    };
    let headers = [(header::CACHE_CONTROL, "no-store")];
    (status, headers, Json(answer)).into_response()
}

#[derive(Deserialize)]
struct ConfigForm {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    client_secret: String,
    #[serde(flatten)]
    settings: PublicSettings,
}

/// The fields that can be shown.
#[derive(Deserialize)]
#[serde(default)]
struct PublicSettings {
    name: String,
    issuer: String,
    client_id: String,
    admin_group: String,
    user_group: String,
    groups_claim: String,
    scopes: String,
    create_accounts: bool,
    session_hours: u32,
    key_days: u32,
}

impl Default for PublicSettings {
    fn default() -> Self {
        let OidcSettings {
            name,
            issuer,
            client_id,
            client_secret: _,
            admin_group,
            user_group,
            groups_claim,
            scopes,
            create_accounts,
            session_hours,
            key_days,
        } = OidcSettings::default();
        Self {
            name,
            issuer,
            client_id,
            admin_group,
            user_group,
            groups_claim,
            scopes,
            create_accounts,
            session_hours,
            key_days,
        }
    }
}

impl ConfigForm {
    /// `current` completes a secret left masked. It never goes to another
    /// provider than the one it was typed for.
    fn settings(self, current: &OidcSettings) -> ApiResult<StoredOidc> {
        let form = self.settings;
        let issuer = form.issuer.trim().to_owned();
        let client_secret = match self.client_secret.as_str() {
            "" => None,
            MASK if current.client_secret.is_some() && issuer != current.issuer => {
                return Err(ApiError::bad_request(
                    "password_needed",
                    "The issuer changed: type the client secret again.",
                ))
            }
            MASK => current.client_secret.clone(),
            typed => Some(Secret::new(typed)),
        };
        if self.enabled && (issuer.is_empty() || form.client_id.trim().is_empty()) {
            return Err(ApiError::bad_request(
                "sso_not_configured",
                "The issuer and the client ID are needed.",
            ));
        }
        if !form
            .scopes
            .split_whitespace()
            .any(|scope| scope == "openid")
        {
            return Err(ApiError::bad_request(
                "invalid_scopes",
                "The scopes must contain openid.",
            ));
        }
        let settings = OidcSettings {
            name: form.name.trim().to_owned(),
            issuer,
            client_id: form.client_id.trim().to_owned(),
            client_secret,
            admin_group: form.admin_group.trim().to_owned(),
            user_group: form.user_group.trim().to_owned(),
            groups_claim: form.groups_claim.trim().to_owned(),
            scopes: form.scopes.trim().to_owned(),
            create_accounts: form.create_accounts,
            session_hours: form.session_hours,
            key_days: form.key_days,
        };
        if !settings.has_valid_delays() {
            return Err(ApiError::bad_request(
                "invalid_delays",
                "Sessions last 1 to 720 hours and keys 1 to 365 days.",
            ));
        }
        Ok(StoredOidc {
            enabled: self.enabled,
            settings,
        })
    }
}

async fn current(state: &ServerState) -> ApiResult<StoredOidc> {
    match state.imposed_oidc() {
        Some(imposed) => Ok(StoredOidc {
            enabled: true,
            settings: imposed.clone(),
        }),
        None => state.run(Store::oidc).await,
    }
}

async fn config(State(state): State<ServerState>, origin: Origin) -> ApiResult<Json<Value>> {
    let StoredOidc { enabled, settings } = current(&state).await?;
    let secret = settings.client_secret.map_or("", |_| MASK);
    let mut answer = json!({
        "enabled": enabled,
        "name": settings.name,
        "issuer": settings.issuer,
        "client_id": settings.client_id,
        "client_secret": secret,
        "admin_group": settings.admin_group,
        "user_group": settings.user_group,
        "groups_claim": settings.groups_claim,
        "scopes": settings.scopes,
        "create_accounts": settings.create_accounts,
        "session_hours": settings.session_hours,
        "key_days": settings.key_days,
    });
    if let (Some(_), Some(fields)) = (state.imposed_oidc(), answer.as_object()) {
        let names: Vec<String> = fields.keys().cloned().collect();
        answer["locked"] = json!(names);
    }
    let address = redirect_uri(&state, &origin);
    answer["logout_uri"] = json!(address.replace(CALLBACK, LOGOUT));
    answer["redirect_uri"] = json!(address);
    Ok(Json(answer))
}

async fn set_config(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<ConfigForm>,
) -> Done {
    if state.imposed_oidc().is_some() {
        return Err(locked());
    }
    let oidc = form.settings(&current(&state).await?.settings)?;
    let target = Some(oidc.settings.issuer.clone());
    audited(&state, &user, "signin.oidc", target, move |store, _| {
        store.save_oidc(&oidc)
    })
    .await?;
    done()
}

/// Tries settings that are not saved yet.
async fn test(
    State(state): State<ServerState>,
    Body(form): Body<ConfigForm>,
) -> ApiResult<Json<Value>> {
    let oidc = form.settings(&current(&state).await?.settings)?;
    Ok(Json(match oidc::check(&oidc.settings).await {
        Ok(()) => json!({ "ok": true }),
        Err(error) => json!({ "ok": false, "error": error.to_string(), "code": error.cause() }),
    }))
}
