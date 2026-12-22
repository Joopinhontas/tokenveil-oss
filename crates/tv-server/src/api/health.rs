use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde_json::{json, Value};

use crate::error::ApiResult;
use crate::health::Check;
use crate::origin::Origin;
use crate::routes::{route, Access, Route};
use crate::state::ServerState;

pub fn routes() -> Vec<Route> {
    vec![
        route(Method::GET, "/healthz", Access::Public, alive),
        route(Method::GET, "/readyz", Access::Public, ready),
        route(Method::GET, "/api/admin/health", Access::Admin, diagnosis),
    ]
}

async fn alive() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

async fn ready(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    state.check_ready().await?;
    Ok(Json(json!({ "status": "ready" })))
}

async fn diagnosis(State(state): State<ServerState>, origin: Origin) -> Json<Vec<Check>> {
    Json(state.health_seen_over(Some(origin.https)).await)
}
