//! Company connections, the policy on personal accounts, and the usage report.

use axum::extract::State;
use axum::http::{header, Method};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tv_providers::{Owner, ProviderKind};

use super::accounts::{credentials, personal_kinds, read_account, refused};
use super::{audited, done, Done};
use crate::access::{Accounts, PersonalRule};
use crate::ai::{company_cache_key, kind};
use crate::csv;
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Filter, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::settings::Secret;
use crate::state::ServerState;
use crate::store::{
    CompanyConnection, ConnectionChange, NewConnection, Store, UsageGroup, UsageRow, User,
};

const MAX_NAME: usize = 100;

pub fn routes() -> Vec<Route> {
    use Access::Admin;
    let (all, one) = ("/api/admin/connections", "/api/admin/connections/{id}");
    let (test_path, default_path) = (
        "/api/admin/connections/{id}/test",
        "/api/admin/connections/{id}/default",
    );
    let policy_path = "/api/admin/connection-policy";
    vec![
        route(Method::GET, all, Admin, list),
        route(Method::POST, all, Admin, create),
        route(Method::PATCH, one, Admin, change),
        route(Method::DELETE, one, Admin, delete),
        route(Method::POST, test_path, Admin, test),
        route(Method::POST, default_path, Admin, make_default),
        route(Method::GET, policy_path, Admin, policy),
        route(Method::POST, policy_path, Admin, change_policy),
        route(Method::GET, "/api/admin/usage", Admin, usage),
        route(Method::GET, "/api/admin/usage.csv", Admin, usage_csv),
    ]
}

/// Contracts are named after the company that signs them, personal accounts
/// after the product.
const COMPANY_NAMES: [(&str, ProviderKind); 2] = [
    ("anthropic", ProviderKind::Claude),
    ("compatible", ProviderKind::Local),
];

/// Accepts both names.
fn company_kind(name: &str) -> Option<ProviderKind> {
    COMPANY_NAMES
        .into_iter()
        .find(|(known, _)| *known == name)
        .map(|(_, kind)| kind)
        .or_else(|| kind(name))
}

fn company_name(provider: &str) -> &str {
    COMPANY_NAMES
        .iter()
        .find(|(_, kind)| kind.id() == provider)
        .map_or(provider, |(name, _)| name)
}

fn shown(connection: &CompanyConnection) -> Value {
    json!({
        "id": connection.id,
        "provider": company_name(&connection.provider),
        "name": connection.name,
        "hint": connection.hint,
        "is_default": connection.is_default,
        "models": connection.allowed_models,
        "groups": connection.groups,
        "state": connection.state,
        "detail": connection.detail,
        "checked_at": connection.checked_at,
        "created_at": connection.created_at,
        "updated_at": connection.updated_at,
        "locked": connection.managed,
    })
}

async fn list(State(state): State<ServerState>) -> ApiResult<Json<Vec<Value>>> {
    let connections = state.run(Store::connections).await?;
    Ok(Json(connections.iter().map(shown).collect()))
}

async fn find(state: &ServerState, id: i64) -> ApiResult<CompanyConnection> {
    let connections = state.run(Store::connections).await?;
    connections
        .into_iter()
        .find(|connection| connection.id == id)
        .ok_or_else(ApiError::not_found)
}

/// A connection that the administration pages may change.
async fn editable(state: &ServerState, id: i64) -> ApiResult<CompanyConnection> {
    let connection = find(state, id).await?;
    if connection.managed {
        return Err(locked());
    }
    Ok(connection)
}

pub fn locked() -> ApiError {
    ApiError::conflict(
        "locked",
        "This setting comes from the configuration of the server. Change it there.",
    )
}

fn checked_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    let valid =
        !name.is_empty() && name.chars().count() <= MAX_NAME && !name.chars().any(char::is_control);
    if valid {
        Ok(name.to_owned())
    } else {
        Err(ApiError::bad_request(
            "invalid_name",
            "The name must have 1 to 100 characters.",
        ))
    }
}

/// Blank lines of a form must not narrow or widen an access.
fn cleaned(list: Vec<String>) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for item in list {
        let item = item.trim();
        if !item.is_empty() && !cleaned.iter().any(|known| known == item) {
            cleaned.push(item.to_owned());
        }
    }
    cleaned
}

#[derive(Deserialize)]
struct NewForm {
    provider: String,
    name: String,
    #[serde(default)]
    models: Vec<String>,
    #[serde(default)]
    groups: Vec<String>,
    credentials: Map<String, Value>,
}

/// Reads and checks credentials. Nothing is sent to the provider yet.
fn prepared(
    state: &ServerState,
    provider: ProviderKind,
    fields: Map<String, Value>,
) -> ApiResult<(Secret, String)> {
    let account = read_account(provider, fields)?;
    state
        .connector()
        .connect(&account, Owner::Company)
        .map_err(refused)?;
    Ok((credentials(&account), account.hint()))
}

async fn create(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<NewForm>,
) -> ApiResult<Json<Value>> {
    let provider = company_kind(&form.provider)
        .ok_or_else(|| ApiError::bad_request("unknown_provider", "Unknown provider."))?;
    let name = checked_name(&form.name)?;
    let (secret, hint) = prepared(&state, provider, form.credentials)?;
    let (models, groups) = (cleaned(form.models), cleaned(form.groups));
    let target = Some(format!("{name} ({})", provider.id()));
    let id = audited(
        &state,
        &user,
        "connection.create",
        target,
        move |store, _| {
            store.add_connection(&NewConnection {
                provider: provider.id(),
                name: &name,
                credentials: &secret,
                hint: &hint,
                allowed_models: &models,
                groups: &groups,
                managed: false,
            })
        },
    )
    .await?;
    saved(&state, id, true).await
}

/// The connection as it now is. New credentials are tried at once: they are
/// kept even when the provider refuses them, and `test` says why.
async fn saved(state: &ServerState, id: i64, try_it: bool) -> ApiResult<Json<Value>> {
    let tried = if try_it {
        Some(tried(state, id).await?)
    } else {
        None
    };
    let mut answer = shown(&find(state, id).await?);
    if let Some(tried) = tried {
        answer["test"] = tried;
    }
    Ok(Json(answer))
}

#[derive(Deserialize)]
struct ChangeForm {
    provider: Option<String>,
    name: Option<String>,
    models: Option<Vec<String>>,
    groups: Option<Vec<String>>,
    /// The whole set of fields, never a part: new credentials cannot reuse a
    /// stored key with another address.
    credentials: Option<Map<String, Value>>,
}

async fn change(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<ChangeForm>,
) -> ApiResult<Json<Value>> {
    let connection = editable(&state, id).await?;
    if form.provider.is_some_and(|p| p != connection.provider) {
        return Err(ApiError::bad_request(
            "provider_fixed",
            "The provider of a connection cannot change. Add another connection.",
        ));
    }
    let name = form.name.as_deref().map(checked_name).transpose()?;
    let provider =
        kind(&connection.provider).ok_or_else(|| ApiError::internal("unknown provider"))?;
    let secret = form
        .credentials
        .map(|fields| prepared(&state, provider, fields))
        .transpose()?;
    let new_secret = secret.is_some();
    let (models, groups) = (form.models.map(cleaned), form.groups.map(cleaned));
    let mut what = Vec::new();
    for (changed, label) in [
        (name.is_some(), "name"),
        (secret.is_some(), "credentials"),
        (models.is_some(), "models"),
        (groups.is_some(), "groups"),
    ] {
        if changed {
            what.push(label);
        }
    }
    let target = Some(format!("{}: {}", connection.name, what.join(", ")));
    let found = audited(
        &state,
        &user,
        "connection.change",
        target,
        move |store, _| {
            store.change_connection(
                id,
                &connection.provider,
                &ConnectionChange {
                    name: name.as_deref(),
                    credentials: secret
                        .as_ref()
                        .map(|(secret, hint)| (secret, hint.as_str())),
                    allowed_models: models.as_deref(),
                    groups: groups.as_deref(),
                },
            )
        },
    )
    .await?;
    if !found {
        return Err(ApiError::not_found());
    }
    state.model_cache().forget(&company_cache_key(id));
    saved(&state, id, new_secret).await
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let target = Some(editable(&state, id).await?.name);
    audited(
        &state,
        &user,
        "connection.delete",
        target,
        move |store, _| store.delete_connection(id),
    )
    .await?;
    state.model_cache().forget(&company_cache_key(id));
    done()
}

async fn make_default(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let target = Some(find(&state, id).await?.name);
    audited(
        &state,
        &user,
        "connection.default",
        target,
        move |store, _| store.set_default_connection(id),
    )
    .await?;
    done()
}

async fn test(State(state): State<ServerState>, Param(id): Param<i64>) -> ApiResult<Json<Value>> {
    tried(&state, id).await.map(Json)
}

/// Calls the provider with the stored credentials.
async fn tried(state: &ServerState, id: i64) -> ApiResult<Value> {
    let credentials = state
        .run(move |store| store.connection_credentials(id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let result = match state.connect(&credentials, Owner::Company) {
        Ok(provider) => provider.verify().await,
        Err(error) => Err(error),
    };
    state.note_contract(id, result.as_ref().map(drop)).await;
    Ok(match result {
        Ok(_) => json!({ "ok": true }),
        Err(error) => json!({ "ok": false, "error": error.to_string(), "code": error.code() }),
    })
}

async fn policy(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let imposed = state.imposed_personal().map(<[_]>::to_vec);
    let locked = imposed.is_some();
    let (rules, stored) = state
        .run(move |store| {
            Ok((
                store.personal_rules(imposed.as_deref())?,
                store.count_personal_accounts()?,
            ))
        })
        .await?;
    let personal: Vec<Value> = personal_kinds()
        .map(|kind| {
            let rule = rules.iter().find(|rule| rule.provider == kind.id());
            json!({
                "provider": kind.id(),
                "enabled": rule.is_some_and(|rule| rule.enabled),
                "groups": rule.map(|rule| rule.groups.as_slice()).unwrap_or_default(),
                "stored": stored.get(kind.id()).copied().unwrap_or(0),
            })
        })
        .collect();
    let mut answer = json!({ "personal": personal });
    if locked {
        answer["locked"] = json!(["personal"]);
    }
    Ok(Json(answer))
}

/// What happens to the accounts that the new policy forbids. They stop working
/// at once in both cases.
#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Stored {
    #[default]
    Keep,
    Delete,
}

#[derive(Deserialize)]
struct PolicyForm {
    personal: Vec<PersonalRule>,
    #[serde(default)]
    stored: Stored,
}

async fn change_policy(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<PolicyForm>,
) -> ApiResult<Json<Value>> {
    if state.imposed_personal().is_some() {
        return Err(locked());
    }
    let mut rules: Vec<PersonalRule> = Vec::new();
    for mut rule in form.personal {
        let known = personal_kinds().any(|kind| kind.id() == rule.provider);
        if !known || rules.iter().any(|other| other.provider == rule.provider) {
            return Err(ApiError::bad_request(
                "unknown_provider",
                "Unknown provider, or named twice.",
            ));
        }
        let groups = cleaned(std::mem::take(&mut rule.groups));
        rule.groups = groups;
        rules.push(rule);
    }
    let on: Vec<String> = rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| match rule.groups.len() {
            0 => format!("{} for everyone", rule.provider),
            n => format!("{} for {n} groups", rule.provider),
        })
        .collect();
    let mut target = if on.is_empty() {
        "off".to_owned()
    } else {
        on.join(", ")
    };
    let delete = form.stored == Stored::Delete;
    if delete {
        target.push_str(", forbidden accounts deleted");
    }
    audited(&state, &user, "personal_accounts.change", Some(target), {
        move |store, _| {
            store.save_personal_rules(&rules)?;
            if delete {
                for user in store.users()? {
                    for provider in Accounts::load(store, &user, None)?.dormant() {
                        store.delete_personal_account(&user.username, provider)?;
                    }
                }
            }
            Ok(())
        }
    })
    .await?;
    policy(State(state)).await
}

#[derive(Deserialize)]
struct Period {
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    group_by: GroupBy,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum GroupBy {
    #[default]
    User,
    Model,
    Connection,
}

fn checked_day(text: String) -> ApiResult<Option<String>> {
    if text.is_empty() {
        return Ok(None);
    }
    let shape: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    if shape == "0000-00-00" {
        Ok(Some(text))
    } else {
        Err(ApiError::bad_request(
            "invalid_date",
            "Dates are written YYYY-MM-DD.",
        ))
    }
}

async fn rows(state: &ServerState, period: Period) -> ApiResult<Vec<UsageRow>> {
    let (from, to) = (checked_day(period.from)?, checked_day(period.to)?);
    let group = match period.group_by {
        GroupBy::User => UsageGroup::User,
        GroupBy::Model => UsageGroup::Model,
        GroupBy::Connection => UsageGroup::Connection,
    };
    state
        .run(move |store| store.usage(from.as_deref(), to.as_deref(), group))
        .await
}

/// Tokens between two days, the last thirty by default. Never any content.
async fn usage(
    State(state): State<ServerState>,
    Filter(period): Filter<Period>,
) -> ApiResult<Json<Vec<UsageRow>>> {
    Ok(Json(rows(&state, period).await?))
}

async fn usage_csv(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Filter(period): Filter<Period>,
) -> ApiResult<impl IntoResponse> {
    let first = match period.group_by {
        GroupBy::User => "user",
        GroupBy::Model => "model",
        GroupBy::Connection => "connection",
    };
    let rows = rows(&state, period).await?;
    let mut text = csv::line(&[
        first,
        "provider",
        "source",
        "requests",
        "input_tokens",
        "output_tokens",
    ]);
    for row in rows {
        text.push_str(&csv::line(&[
            &row.label,
            row.provider.as_deref().unwrap_or_default(),
            row.source,
            &row.requests.to_string(),
            &row.input_tokens.to_string(),
            &row.output_tokens.to_string(),
        ]));
    }
    audit_export(&state, &user).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"tokenveil-usage.csv\"",
            ),
        ],
        text,
    ))
}

async fn audit_export(state: &ServerState, user: &User) -> ApiResult<()> {
    audited(state, user, "usage.export", None, |_, _| Ok(())).await
}
