//! What the setup tool of the coding agents asks before it configures them.

use axum::extract::State;
use axum::http::Method;
use axum::Json;

use crate::error::{ApiError, ApiResult};
use crate::ports::Modes;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;

pub fn routes() -> Vec<Route> {
    vec![route(Method::GET, "/gateway/modes", Access::Gateway, modes)]
}

async fn modes(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Modes>> {
    let shared = state.clone();
    let modes = state
        .run(move |_| shared.gateway_modes(&user.username))
        .await?;
    modes.map(Json).ok_or_else(ApiError::unauthorized)
}
