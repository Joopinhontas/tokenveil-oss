use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{audited, done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{CustomTerm, NewTerm, Role, User};
use crate::veil;

const MAX_TERM_CHARS: usize = 1_000;
const MAX_IMPORT: usize = 10_000;

pub fn routes() -> Vec<Route> {
    use Access::{Admin, User};
    let base = "/api/custom-terms";
    vec![
        route(Method::GET, base, User, list),
        route(Method::POST, base, User, add),
        route(Method::DELETE, "/api/custom-terms/{id}", User, delete),
        route(Method::POST, "/api/custom-terms/{id}/lock", Admin, lock),
        route(Method::POST, "/api/custom-terms/{id}/unlock", Admin, unlock),
        route(
            Method::POST,
            "/api/custom-terms/bulk-lock",
            Admin,
            bulk_lock,
        ),
        route(Method::POST, "/api/custom-terms/{id}/deploy", Admin, deploy),
        route(Method::POST, "/api/custom-terms/import", Admin, import),
    ]
}

/// An administrator sees every term, others see their own. They are not told
/// what the organisation protects: the names of its clients are among it.
async fn list(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Vec<CustomTerm>>> {
    let terms = state
        .run(move |store| match user.role {
            Role::Admin => store.all_terms(),
            Role::User => store.own_terms(&user.username),
        })
        .await?;
    Ok(Json(terms))
}

#[derive(Deserialize)]
struct TermPayload {
    term: String,
    #[serde(default)]
    is_regex: bool,
    #[serde(default)]
    label: String,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    scope_username: Option<String>,
}

impl TermPayload {
    fn check(self) -> ApiResult<NewTerm> {
        let term = self.term.trim().to_owned();
        // A term that starts with an invisible mark would pass for an
        // expression.
        let invisible = term.chars().any(char::is_control);
        if term.is_empty() || term.chars().count() > MAX_TERM_CHARS || invisible {
            return Err(ApiError::bad_request(
                "invalid_term",
                "The term must have 1 to 1000 characters, on one line.",
            ));
        }
        if self.is_regex {
            veil::compile(&term).map_err(|error| {
                ApiError::bad_request("invalid_regex", format!("Invalid expression: {error}"))
            })?;
        }
        Ok(NewTerm {
            term,
            is_regex: self.is_regex,
            label: veil::label(&self.label).as_str().to_owned(),
            locked: self.locked,
            scope_username: self.scope_username,
        })
    }
}

/// The term of an administrator applies to everyone. The term of another user
/// applies to them alone, until an administrator deploys it.
async fn add(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<TermPayload>,
) -> ApiResult<Json<Value>> {
    let mut term = payload.check()?;
    let admin = user.role == Role::Admin;
    term.locked &= admin;
    term.scope_username = (!admin).then(|| user.username.clone());
    let mut answer = json!({
        "term": term.term,
        "is_regex": term.is_regex,
        "label": term.label,
        "locked": term.locked,
        "scope_username": term.scope_username,
    });
    let id = audited(&state, &user, "term.create", None, move |store, user| {
        Ok(store.add_terms(user, &[term])?.first().copied())
    })
    .await?;
    answer["id"] = json!(id);
    Ok(Json(answer))
}

fn may_delete(user: &User, term: &CustomTerm) -> ApiResult<()> {
    if user.role == Role::Admin {
        return Ok(());
    }
    if term.locked {
        return Err(ApiError::forbidden(
            "term_locked",
            "This term was locked by an administrator.",
        ));
    }
    Ok(())
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    // Terms of others and of the organisation are reported as missing.
    let reader = user.clone();
    let terms = state
        .run(move |store| match reader.role {
            Role::Admin => store.all_terms(),
            Role::User => store.own_terms(&reader.username),
        })
        .await?;
    let term = terms
        .iter()
        .find(|term| term.id == id)
        .ok_or_else(ApiError::not_found)?;
    may_delete(&user, term)?;
    let target = Some(id.to_string());
    audited(&state, &user, "term.delete", target, move |store, _| {
        store.delete_term(id)
    })
    .await?;
    done()
}

async fn set_locked(state: ServerState, user: User, ids: Vec<i64>, locked: bool) -> Done {
    let event = if locked { "term.lock" } else { "term.unlock" };
    let target = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let count = audited(&state, &user, event, Some(target), move |store, _| {
        store.lock_terms(&ids, locked)
    })
    .await?;
    Ok(Json(json!({ "ok": true, "count": count })))
}

async fn lock(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    set_locked(state, user, vec![id], true).await
}

async fn unlock(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    set_locked(state, user, vec![id], false).await
}

#[derive(Deserialize)]
struct BulkLock {
    ids: Vec<i64>,
    locked: bool,
}

async fn bulk_lock(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<BulkLock>,
) -> Done {
    if payload.ids.is_empty() {
        return Err(ApiError::bad_request(
            "nothing_selected",
            "No term selected.",
        ));
    }
    set_locked(state, user, payload.ids, payload.locked).await
}

#[derive(Deserialize)]
struct Deploy {
    /// `all`, `creator`, or a user name.
    scope: String,
}

async fn deploy(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(payload): Body<Deploy>,
) -> Done {
    let terms = state.run(|store| store.all_terms()).await?;
    let term = terms
        .into_iter()
        .find(|term| term.id == id)
        .ok_or_else(ApiError::not_found)?;
    let scope = match payload.scope.as_str() {
        "all" => None,
        "creator" => term.created_by,
        name => Some(name.to_owned()),
    };
    let target = format!("{id} for {}", scope.as_deref().unwrap_or("everyone"));
    audited(
        &state,
        &user,
        "term.deploy",
        Some(target),
        move |store, _| store.scope_term(id, scope.as_deref()),
    )
    .await?;
    done()
}

#[derive(Deserialize)]
struct Import {
    terms: Vec<TermPayload>,
}

async fn import(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Import>,
) -> Done {
    let received = payload.terms.len();
    if received > MAX_IMPORT {
        return Err(ApiError::invalid_body("at most 10000 terms at a time"));
    }
    let terms: Vec<NewTerm> = payload
        .terms
        .into_iter()
        .filter_map(|term| term.check().ok())
        .collect();
    let imported = terms.len();
    let target = Some(format!("{imported} terms"));
    audited(&state, &user, "term.import", target, move |store, user| {
        store.add_terms(user, &terms)
    })
    .await?;
    Ok(Json(json!({
        "ok": true,
        "imported": imported,
        "skipped": received - imported,
    })))
}
