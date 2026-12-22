//! Installation wizard. Its progress is stored, so that leaving halfway
//! resumes at the same step.

use axum::extract::State;
use axum::http::{header, Method};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::session::WithCookie;
use super::{done, Done};
use crate::auth::{check_new_username, password, session};
use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::origin::Origin;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{AuditEvent, DbError, Store};

const STEP: &str = "setup_step";

pub fn routes() -> Vec<Route> {
    vec![
        route(Method::GET, "/api/setup/status", Access::Public, status),
        route(
            Method::POST,
            "/api/setup/admin",
            Access::Public,
            create_admin,
        ),
        route(Method::POST, "/api/setup/step", Access::Admin, change_step),
        route(Method::POST, "/api/setup/complete", Access::Admin, complete),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Admin,
    Provider,
    Signin,
    Tools,
    Check,
}

/// Where the wizard stands, `None` when it is finished.
pub fn step(store: &Store) -> Result<Option<Step>, DbError> {
    if store.has_admin()? {
        store.setting(STEP)
    } else {
        Ok(Some(Step::Admin))
    }
}

async fn status(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let step = state.run(step).await?;
    Ok(Json(json!({ "needed": step.is_some(), "step": step })))
}

#[derive(Deserialize)]
struct FirstAdmin {
    code: String,
    username: String,
    password: String,
}

async fn create_admin(
    State(state): State<ServerState>,
    origin: Origin,
    Body(payload): Body<FirstAdmin>,
) -> ApiResult<WithCookie> {
    let finished = || ApiError::conflict("setup_done", "An administrator already exists.");
    if state.run(Store::has_admin).await? {
        return Err(finished());
    }
    state
        .limits()
        .setup_per_address
        .attempt(&origin.address.to_string())
        .map_err(ApiError::too_many_requests)?;
    if !state.setup().matches(&payload.code) {
        return Err(ApiError::forbidden(
            "wrong_setup_code",
            "This is not the setup code printed in the server output.",
        ));
    }
    let username = payload.username.trim().to_owned();
    check_new_username(&username)?;
    password::check_new(&payload.password)?;
    let hash = password::hash(&payload.password).await?;
    let user = state
        .run(move |store| {
            store.save_setting(STEP, &Step::Provider)?;
            if !store.create_first_admin(&username, &hash)? {
                return Ok(Err(store.has_admin()?));
            }
            store.audit(&AuditEvent {
                username: &username,
                event: "setup.admin",
                target: Some(&username),
            })?;
            Ok(Ok(store.user(&username)?))
        })
        .await?;
    let user = match user {
        Ok(user) => user.ok_or_else(|| ApiError::internal("the new account is missing"))?,
        Err(true) => return Err(finished()),
        Err(false) => {
            return Err(ApiError::conflict(
                "username_taken",
                "This name is already used by an account without administrator rights.",
            ))
        }
    };
    state.setup().discard();
    let cookie = session::open(&state, &user, &origin).await?;
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "username": user.username })),
    ))
}

#[derive(Deserialize)]
struct StepChange {
    step: Step,
}

async fn change_step(State(state): State<ServerState>, Body(payload): Body<StepChange>) -> Done {
    if payload.step == Step::Admin {
        return Err(ApiError::bad_request(
            "invalid_step",
            "The administrator already exists.",
        ));
    }
    state
        .run(move |store| store.save_setting(STEP, &payload.step))
        .await?;
    done()
}

async fn complete(State(state): State<ServerState>, CurrentUser(user): CurrentUser) -> Done {
    state
        .run(move |store| {
            store.delete_setting(STEP)?;
            store.audit(&AuditEvent {
                username: &user.username,
                event: "setup.complete",
                target: None,
            })
        })
        .await?;
    done()
}
