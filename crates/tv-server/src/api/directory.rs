//! Settings of the LDAP directory and the tenants found in it. The names of
//! the fields are those of the environment variables.

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{json, Value};

use super::connections::locked;
use super::{audited, done, Done, MASK};
use crate::auth::directory::Backend;
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::settings::{LdapSettings, Secret};
use crate::state::ServerState;
use crate::store::Store;

pub fn routes() -> Vec<Route> {
    use Access::Admin;
    let backend_path = "/api/admin/auth-backend";
    let config_path = "/api/admin/ldap-config";
    let tenants_path = "/api/admin/ldap-tenants";
    let tenant_path = "/api/admin/ldap-tenants/{id}";
    vec![
        route(Method::GET, backend_path, Admin, backend),
        route(Method::POST, backend_path, Admin, set_backend),
        route(Method::GET, config_path, Admin, config),
        route(Method::POST, config_path, Admin, set_config),
        route(Method::POST, "/api/admin/ldap-config/test", Admin, test),
        route(Method::GET, tenants_path, Admin, tenants),
        route(Method::POST, tenants_path, Admin, add_tenant),
        route(Method::PATCH, tenant_path, Admin, change_tenant),
        route(Method::DELETE, tenant_path, Admin, delete_tenant),
    ]
}

const FIELDS: [&str; 11] = [
    "LDAP_SERVER",
    "LDAP_BASE_DN",
    "LDAP_SEARCH_FILTER",
    "LDAP_BIND_DN",
    "LDAP_BIND_PASSWORD",
    "LDAP_USE_SSL",
    "LDAP_USER_DN_TEMPLATE",
    "LDAP_REQUIRE_GROUP_DN",
    "LDAP_ALLOW_PLAIN",
    "LDAP_CHECK_MINUTES",
    "LDAP_MAX_SILENCE_HOURS",
];

/// What the forms send: texts only, as in the environment.
#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", default)]
#[derive(Default)]
struct Form {
    ldap_server: String,
    ldap_base_dn: String,
    ldap_search_filter: String,
    ldap_bind_dn: String,
    ldap_bind_password: String,
    ldap_use_ssl: String,
    ldap_user_dn_template: String,
    ldap_require_group_dn: String,
    /// Absent from a form that does not show this choice: it is then kept,
    /// for the same server only.
    ldap_allow_plain: Option<String>,
    /// Absent or empty: kept.
    ldap_check_minutes: String,
    ldap_max_silence_hours: String,
}

impl Form {
    /// `current` completes a password left masked. It never goes to another
    /// server than the one it was typed for.
    fn settings(self, current: &LdapSettings) -> ApiResult<LdapSettings> {
        let on = |text: &str| text.trim().eq_ignore_ascii_case("true");
        let trimmed = |text: String| text.trim().to_owned();
        let server = trimmed(self.ldap_server);
        let bind_password = match self.ldap_bind_password.as_str() {
            "" => None,
            MASK if current.bind_password.is_some() && server != current.server => {
                return Err(ApiError::bad_request(
                    "password_needed",
                    "The server changed: type the password of the service account again.",
                ))
            }
            MASK => current.bind_password.clone(),
            typed => Some(Secret::new(typed)),
        };
        let allow_plain = match &self.ldap_allow_plain {
            Some(choice) => on(choice),
            None => current.allow_plain && server == current.server,
        };
        let delay = |typed: &str, current: u32| match typed.trim() {
            "" => Some(current),
            typed => typed.parse().ok(),
        };
        let (Some(check_minutes), Some(max_silence_hours)) = (
            delay(&self.ldap_check_minutes, current.check_minutes),
            delay(&self.ldap_max_silence_hours, current.max_silence_hours),
        ) else {
            return Err(invalid_delays());
        };
        let settings = LdapSettings {
            server,
            base_dn: trimmed(self.ldap_base_dn),
            search_filter: trimmed(self.ldap_search_filter),
            bind_dn: trimmed(self.ldap_bind_dn),
            bind_password,
            use_ssl: on(&self.ldap_use_ssl),
            user_dn_template: trimmed(self.ldap_user_dn_template),
            require_group_dn: trimmed(self.ldap_require_group_dn),
            allow_plain,
            check_minutes,
            max_silence_hours,
        };
        if !settings.has_valid_delays() {
            return Err(invalid_delays());
        }
        Ok(settings)
    }
}

fn invalid_delays() -> ApiError {
    ApiError::bad_request(
        "invalid_delays",
        "The directory is asked every 1 to 1440 minutes, and may stay silent 1 to 168 hours, \
         at least twice the time between two checks.",
    )
}

async fn current(state: &ServerState) -> ApiResult<LdapSettings> {
    match state.imposed_ldap() {
        Some(imposed) => Ok(imposed.clone()),
        None => state.run(Store::ldap_settings).await,
    }
}

async fn backend(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    if state.imposed_ldap().is_some() {
        return Ok(Json(
            json!({ "backend": Backend::Ldap, "locked": ["backend"] }),
        ));
    }
    let backend = state.run(Store::auth_backend).await?;
    Ok(Json(json!({ "backend": backend })))
}

#[derive(Deserialize)]
struct BackendChange {
    backend: Backend,
}

async fn set_backend(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<BackendChange>,
) -> Done {
    if state.imposed_ldap().is_some() {
        return Err(locked());
    }
    let backend = payload.backend;
    if backend == Backend::Ldap && current(&state).await?.server.is_empty() {
        return Err(ApiError::conflict(
            "ldap_not_configured",
            "Fill in the settings of the directory first.",
        ));
    }
    let target = match backend {
        Backend::Local => "local",
        Backend::Ldap => "ldap",
    };
    audited(&state, &user, "signin.backend", Some(target.into()), {
        move |store, _| store.save_auth_backend(backend)
    })
    .await?;
    state.watch().now();
    done()
}

async fn config(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let settings = current(&state).await?;
    let text = |on: bool| if on { "true" } else { "false" };
    let password = settings.bind_password.map_or("", |_| MASK);
    let mut answer = json!({
        "LDAP_SERVER": settings.server,
        "LDAP_BASE_DN": settings.base_dn,
        "LDAP_SEARCH_FILTER": settings.search_filter,
        "LDAP_BIND_DN": settings.bind_dn,
        "LDAP_BIND_PASSWORD": password,
        "LDAP_USE_SSL": text(settings.use_ssl),
        "LDAP_USER_DN_TEMPLATE": settings.user_dn_template,
        "LDAP_REQUIRE_GROUP_DN": settings.require_group_dn,
        "LDAP_ALLOW_PLAIN": text(settings.allow_plain),
        "LDAP_CHECK_MINUTES": settings.check_minutes.to_string(),
        "LDAP_MAX_SILENCE_HOURS": settings.max_silence_hours.to_string(),
    });
    if state.imposed_ldap().is_some() {
        answer["locked"] = json!(FIELDS);
    }
    Ok(Json(answer))
}

async fn set_config(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<Form>,
) -> Done {
    if state.imposed_ldap().is_some() {
        return Err(locked());
    }
    let settings = form.settings(&current(&state).await?)?;
    let target = Some(settings.server.clone());
    audited(&state, &user, "signin.ldap", target, move |store, _| {
        store.save_ldap_settings(&settings)
    })
    .await?;
    state.watch().now();
    done()
}

/// Tries settings that are not saved yet.
async fn test(State(state): State<ServerState>, Body(form): Body<Form>) -> ApiResult<Json<Value>> {
    let settings = form.settings(&current(&state).await?)?;
    Ok(Json(match settings.check().await {
        Ok(()) => json!({ "ok": true }),
        Err(error) => json!({ "ok": false, "error": error.to_string(), "code": error.code() }),
    }))
}

/// The number of members is for information: no limit applies to it.
async fn tenants(State(state): State<ServerState>) -> ApiResult<Json<Vec<Value>>> {
    let tenants = state.run(Store::tenants).await?;
    let directory = state.directory().await?;
    let rows = tenants.into_iter().map(|tenant| {
        let directory = directory.as_ref();
        async move {
            let count = match directory {
                Some(directory) => directory.count_members(&tenant.group_dn).await,
                None => None,
            };
            json!({
                "id": tenant.id,
                "name": tenant.name,
                "group_dn": tenant.group_dn,
                "current_count": count,
            })
        }
    });
    Ok(Json(join_all(rows).await))
}

#[derive(Deserialize)]
struct TenantForm {
    name: String,
    group_dn: String,
}

impl TenantForm {
    fn checked(self) -> ApiResult<(String, String)> {
        let (name, group) = (self.name.trim(), self.group_dn.trim());
        if name.is_empty() || !group.contains('=') {
            return Err(ApiError::bad_request(
                "invalid_tenant",
                "A tenant needs a name and the DN of a group.",
            ));
        }
        Ok((name.to_owned(), group.to_owned()))
    }
}

async fn add_tenant(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<TenantForm>,
) -> ApiResult<Json<Value>> {
    let (name, group) = form.checked()?;
    let target = Some(name.clone());
    let id = audited(&state, &user, "tenant.create", target, move |store, _| {
        store.add_tenant(&name, &group)
    })
    .await?;
    Ok(Json(json!({ "id": id })))
}

async fn change_tenant(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<TenantForm>,
) -> Done {
    let (name, group) = form.checked()?;
    let target = Some(name.clone());
    let found = audited(&state, &user, "tenant.change", target, move |store, _| {
        store.change_tenant(id, &name, &group)
    })
    .await?;
    if found {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

async fn delete_tenant(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let target = Some(id.to_string());
    let found = audited(&state, &user, "tenant.delete", target, move |store, _| {
        store.delete_tenant(id)
    })
    .await?;
    if found {
        done()
    } else {
        Err(ApiError::not_found())
    }
}
