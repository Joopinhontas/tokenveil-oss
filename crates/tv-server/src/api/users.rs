use axum::extract::{Path, State};
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::projects::refused;
use super::{audited, done, Done};
use crate::auth::{check_new_username, password};
use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{AuditEvent, Role, Store};

pub fn routes() -> Vec<Route> {
    use Access::Admin;
    vec![
        route(Method::GET, "/api/admin/users", Admin, list),
        route(Method::POST, "/api/admin/users", Admin, create),
        route(
            Method::POST,
            "/api/admin/users/same-person",
            Admin,
            same_person,
        ),
        route(Method::DELETE, "/api/admin/users/{username}", Admin, delete),
        route(
            Method::PATCH,
            "/api/admin/users/{username}/role",
            Admin,
            set_role,
        ),
        route(
            Method::POST,
            "/api/admin/users/{username}/password",
            Admin,
            set_password,
        ),
    ]
}

async fn list(State(state): State<ServerState>) -> ApiResult<Json<Vec<Value>>> {
    let users = state.run(Store::users).await?;
    let users = users.into_iter().map(|user| {
        json!({
            "username": user.username,
            "created_at": user.created_at,
            "role": user.role,
            "source": user.source,
            "tenant": user.tenant,
            "last_login_at": user.last_login_at,
            "closed": user.closed,
            "new_identifier": user.new_identifier,
        })
    });
    Ok(Json(users.collect()))
}

#[derive(Deserialize)]
struct NewUser {
    username: String,
    password: String,
    #[serde(default = "default_role")]
    role: String,
}

fn default_role() -> String {
    "user".into()
}

fn parse_role(text: &str) -> ApiResult<Role> {
    match text {
        "user" => Ok(Role::User),
        "admin" => Ok(Role::Admin),
        _ => Err(ApiError::bad_request(
            "invalid_role",
            "The role must be user or admin.",
        )),
    }
}

async fn create(
    State(state): State<ServerState>,
    CurrentUser(admin): CurrentUser,
    Body(payload): Body<NewUser>,
) -> ApiResult<Json<Value>> {
    let username = payload.username.trim().to_owned();
    check_new_username(&username)?;
    password::check_new(&payload.password)?;
    let role = parse_role(&payload.role)?;
    let hash = password::hash(&payload.password).await?;
    let answer = json!({ "username": username, "role": role });
    let target = Some(format!("{username} ({})", payload.role));
    let created = audited(&state, &admin, "user.create", target, move |store, _| {
        store.create_local_user(&username, &hash, role)
    })
    .await?;
    if !created {
        return Err(ApiError::conflict(
            "username_taken",
            "This account already exists.",
        ));
    }
    Ok(Json(answer))
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(admin): CurrentUser,
    Path(username): Path<String>,
) -> Done {
    if username.eq_ignore_ascii_case(&admin.username) {
        return Err(ApiError::bad_request(
            "own_account",
            "You cannot delete your own account.",
        ));
    }
    let target = Some(username.clone());
    // Read first: the accounts go with the user.
    let accounts = audited(&state, &admin, "user.delete", target, move |store, _| {
        let accounts = store.connector_accounts_of(&username)?;
        Ok(store.delete_user(&username)?.map(|()| accounts))
    })
    .await?
    .map_err(refused)?;
    state.revoke_accounts(accounts);
    done()
}

/// Accounts of the directory, each with the identifier that the administrator
/// was shown: what they confirm is this entry, and not whoever comes next.
#[derive(Deserialize)]
struct SamePeople {
    users: Vec<SamePerson>,
}

#[derive(Deserialize)]
struct SamePerson {
    username: String,
    id: String,
}

/// The company made its directory again: the same people have new identifiers.
async fn same_person(
    State(state): State<ServerState>,
    CurrentUser(admin): CurrentUser,
    Body(payload): Body<SamePeople>,
) -> Done {
    let people: Vec<(String, String)> = payload
        .users
        .into_iter()
        .map(|person| (person.username, person.id))
        .collect();
    if people.is_empty() {
        return Err(ApiError::bad_request(
            "nobody_chosen",
            "Choose at least one account.",
        ));
    }
    // One line of the audit log for each account, or one for the refusal.
    let same = state
        .run(move |store| {
            let same = store.same_people(&admin.username, &people)?;
            if !same {
                store.audit(&AuditEvent {
                    username: &admin.username,
                    event: "user.same_person.refused",
                    target: None,
                })?;
            }
            Ok(same)
        })
        .await?;
    if !same {
        return Err(ApiError::conflict(
            "directory_changed",
            "The directory says something else about these accounts now. Read the list again.",
        ));
    }
    state.watch().now();
    done()
}

#[derive(Deserialize)]
struct RoleChange {
    role: String,
}

async fn set_role(
    State(state): State<ServerState>,
    CurrentUser(admin): CurrentUser,
    Path(username): Path<String>,
    Body(payload): Body<RoleChange>,
) -> Done {
    let role = parse_role(&payload.role)?;
    if username.eq_ignore_ascii_case(&admin.username) && role != Role::Admin {
        return Err(ApiError::bad_request(
            "own_account",
            "You cannot remove your own administrator rights.",
        ));
    }
    let target = Some(format!("{username} ({})", payload.role));
    let changed = audited(&state, &admin, "user.role", target, move |store, _| {
        store.set_role(&username, role)
    })
    .await?;
    if changed {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Deserialize)]
struct NewPassword {
    password: String,
}

async fn set_password(
    State(state): State<ServerState>,
    CurrentUser(admin): CurrentUser,
    Path(username): Path<String>,
    Body(payload): Body<NewPassword>,
) -> Done {
    password::check_new(&payload.password)?;
    let hash = password::hash(&payload.password).await?;
    let target = Some(username.clone());
    let changed = audited(&state, &admin, "user.password", target, move |store, _| {
        store.set_password(&username, &hash)
    })
    .await?;
    if changed {
        done()
    } else {
        Err(ApiError::not_found())
    }
}
