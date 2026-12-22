//! Who uses a project and who owns it. The shapes are in `docs/projects.md`.

use std::future::Future;

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::projects::{recorded, refused};
use super::{done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{Member, Ownership, Right, Sharing, Store, User};

const MAX_MEMBERS: usize = 500;

pub fn routes() -> Vec<Route> {
    use Access::{Admin, User};
    let members = "/api/projects/{id}/members";
    let given = "/api/admin/projects/{id}/owner";
    vec![
        route(Method::GET, members, User, sharing),
        route(Method::PUT, members, User, share),
        route(Method::POST, "/api/projects/{id}/leave", User, leave),
        route(Method::PUT, "/api/projects/{id}/owner", User, give),
        route(Method::GET, "/api/admin/projects", Admin, ownerships),
        route(Method::PUT, given, Admin, reassign),
    ]
}

async fn sharing(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Sharing>> {
    let sharing = state.run(move |store| store.project_sharing(&user.username, id));
    sharing.await?.map(Json).map_err(refused)
}

/// Runs a change that says whether an account exists. Colleagues may know
/// each other, but nobody should try a list of names: the wrong ones are
/// counted, and after too many the user has to wait.
async fn guessing<T>(
    state: &ServerState,
    user: &User,
    change: impl Future<Output = ApiResult<T>>,
) -> ApiResult<T> {
    let names = &state.limits().unknown_names;
    // Counted before the answer is known, see `Throttle::attempt`.
    names
        .attempt(&user.username)
        .map_err(ApiError::too_many_requests)?;
    let result = change.await;
    let is_wrong = matches!(&result, Err(error) if error.code() == "unknown_user");
    if !is_wrong {
        names.take_back(&user.username);
    }
    result
}

#[derive(Deserialize)]
struct SharingForm {
    everyone: Option<Right>,
    #[serde(default)]
    members: Vec<Member>,
}

async fn share(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<SharingForm>,
) -> ApiResult<Json<Sharing>> {
    if form.members.len() > MAX_MEMBERS {
        return Err(ApiError::bad_request(
            "too_many_members",
            format!("A project is shared with {MAX_MEMBERS} people at most, or with everyone."),
        ));
    }
    let sharing = Sharing {
        everyone: form.everyone,
        members: form.members,
    };
    let username = user.username.clone();
    let known = state
        .run(move |store| store.project_sharing(&username, id))
        .await?
        .map_or(Vec::new(), |sharing| sharing.members);
    let is_known = |member: &Member| {
        let mut known = known.iter();
        known.any(|known| known.username.eq_ignore_ascii_case(&member.username))
    };
    // Taking somebody off the list is never delayed.
    let tells_nothing = sharing.members.iter().all(is_known);
    let change = recorded(&state, &user, "project.share", id, move |store, user| {
        Ok(match store.share_project(user, id, &sharing)? {
            Ok(()) => store.project_sharing(user, id)?,
            Err(refusal) => Err(refusal),
        })
    });
    let sharing = if tells_nothing {
        change.await
    } else {
        guessing(&state, &user, change).await
    };
    sharing.map(Json)
}

async fn leave(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    recorded(&state, &user, "project.leave", id, move |store, user| {
        store.leave_project(user, id)
    })
    .await?;
    done()
}

#[derive(Deserialize)]
struct NewOwner {
    username: String,
}

fn given(lost_terms: i64) -> Json<Value> {
    Json(json!({ "ok": true, "lost_terms": lost_terms }))
}

async fn give(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<NewOwner>,
) -> ApiResult<Json<Value>> {
    let change = recorded(&state, &user, "project.transfer", id, move |store, user| {
        store.transfer_project(Some(user), id, &form.username)
    });
    guessing(&state, &user, change).await.map(given)
}

async fn ownerships(State(state): State<ServerState>) -> ApiResult<Json<Vec<Ownership>>> {
    Ok(Json(state.run(Store::ownerships).await?))
}

/// The administrator learns nothing about the project, and gets no right.
async fn reassign(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<NewOwner>,
) -> ApiResult<Json<Value>> {
    if form.username.eq_ignore_ascii_case(&user.username) {
        return Err(ApiError::bad_request(
            "own_account",
            "An administrator cannot take the project of somebody else.",
        ));
    }
    let change = recorded(&state, &user, "project.transfer", id, move |store, _| {
        store.transfer_project(None, id, &form.username)
    });
    change.await.map(given)
}
