//! The AI accounts of the signed-in user, and the models they may use.

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tv_providers::{Account, Owner, ProviderError, ProviderKind};

use super::{audited, done, Done};
use crate::access::personal_off;
use crate::ai::{kind, personal_cache_key, CatalogEntry};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Filter, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::settings::Secret;
use crate::state::ServerState;
use crate::store::User;

pub fn routes() -> Vec<Route> {
    use Access::User;
    let link_path = "/api/account/{provider}/link";
    vec![
        route(Method::GET, "/api/account", User, account),
        route(Method::GET, "/api/models", User, models),
        route(Method::POST, link_path, User, link),
        route(Method::DELETE, link_path, User, unlink),
        // Older names of the same actions for Claude.
        route(
            Method::POST,
            "/api/account/claude/api-key",
            User,
            link_claude,
        ),
        route(Method::DELETE, "/api/account/link", User, unlink_claude),
    ]
}

async fn account(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Value>> {
    let accounts = state.accounts(&user).await?;
    let usable: Vec<&str> = accounts.personal().collect();
    let linked = |kind: ProviderKind| usable.contains(&kind.id());
    let by_key = |kind: ProviderKind| linked(kind).then_some("api_key");
    let allowed: Vec<&str> = personal_kinds()
        .map(ProviderKind::id)
        .filter(|id| accounts.personal_allowed(id))
        .collect();
    let dormant: Vec<&str> = accounts.dormant().collect();
    Ok(Json(json!({
        "username": user.username,
        "role": user.role,
        "source": user.source,
        "groups": user.groups,
        "tenant": user.tenant,
        "last_login_at": user.last_login_at,
        "linked": linked(ProviderKind::Claude),
        "claude_link_method": by_key(ProviderKind::Claude),
        "auth_method": by_key(ProviderKind::Claude),
        "api_provider": null,
        "gemini_linked": linked(ProviderKind::Gemini),
        "gemini_link_method": by_key(ProviderKind::Gemini),
        "vertex_linked": linked(ProviderKind::Vertex),
        "bedrock_linked": linked(ProviderKind::Bedrock),
        "openai_linked": linked(ProviderKind::Openai),
        "mistral_linked": linked(ProviderKind::Mistral),
        "azure_linked": linked(ProviderKind::Azure),
        // GitHub closed its model service.
        "github_linked": false,
        "github_oauth_available": false,
        "personal_allowed": allowed,
        "personal_disabled": dormant,
    })))
}

/// Providers where an employee can have an account of their own.
pub fn personal_kinds() -> impl Iterator<Item = ProviderKind> {
    ProviderKind::ALL
        .into_iter()
        .filter(|kind| !matches!(kind, ProviderKind::Copilot | ProviderKind::Local))
}

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    all: String,
}

async fn models(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Filter(filter): Filter<Catalog>,
) -> ApiResult<Json<Value>> {
    let all = matches!(filter.all.as_str(), "1" | "true");
    let catalog: Vec<CatalogEntry> = state.catalog(&user, all).await?;
    Ok(Json(json!({ "catalog": catalog })))
}

type Fields = Map<String, Value>;

async fn link(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(provider): Param<String>,
    Body(fields): Body<Fields>,
) -> ApiResult<Json<Value>> {
    let kind = kind(&provider)
        .filter(|kind| personal_kinds().any(|known| known == *kind))
        .ok_or_else(ApiError::not_found)?;
    save(&state, &user, kind, fields).await
}

async fn link_claude(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(fields): Body<Fields>,
) -> ApiResult<Json<Value>> {
    save(&state, &user, ProviderKind::Claude, fields).await
}

/// Reads the form of an account. The error never quotes a credential.
pub fn read_account(provider: ProviderKind, mut fields: Fields) -> ApiResult<Account> {
    fields.insert("provider".into(), json!(provider.id()));
    let given = Secret::new(Value::Object(fields).to_string());
    Account::from_json(given.expose()).map_err(refused)
}

pub fn refused(error: ProviderError) -> ApiError {
    ApiError::bad_request(error.code(), error.to_string())
}

/// What to encrypt, without the fields that the provider layer ignored.
pub fn credentials(account: &Account) -> Secret {
    Secret::new(account.to_plaintext_json().expose())
}

/// Stores an account once the provider has accepted it.
async fn save(
    state: &ServerState,
    user: &User,
    kind: ProviderKind,
    fields: Fields,
) -> ApiResult<Json<Value>> {
    let provider = kind.id();
    if !state.accounts(user).await?.personal_allowed(provider) {
        return Err(personal_off());
    }
    let account = read_account(kind, fields)?;
    let connected = state
        .connector()
        .connect(&account, Owner::Person)
        .map_err(refused)?;
    connected.verify().await.map_err(refused)?;
    let credentials = credentials(&account);
    let target = Some(provider.to_owned());
    audited(state, user, "account.link", target, move |store, user| {
        store.save_personal_account(user, provider, &credentials)
    })
    .await?;
    state
        .model_cache()
        .forget(&personal_cache_key(&user.username, provider));
    Ok(Json(json!({ "linked": true })))
}

async fn unlink(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(provider): Param<String>,
) -> Done {
    let kind = kind(&provider).ok_or_else(ApiError::not_found)?;
    forget(&state, &user, kind).await
}

async fn unlink_claude(State(state): State<ServerState>, CurrentUser(user): CurrentUser) -> Done {
    forget(&state, &user, ProviderKind::Claude).await
}

/// Possible even while the policy forbids the account.
async fn forget(state: &ServerState, user: &User, kind: ProviderKind) -> Done {
    let provider = kind.id();
    let target = Some(provider.to_owned());
    audited(state, user, "account.unlink", target, move |store, user| {
        store.delete_personal_account(user, provider)
    })
    .await?;
    state
        .model_cache()
        .forget(&personal_cache_key(&user.username, provider));
    done()
}
