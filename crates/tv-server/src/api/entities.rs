//! Categories of sensitive data that the organisation does not want masked.

use std::collections::BTreeSet;

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tv_core::EntityType;

use super::audited;
use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::veil::CATEGORIES;

pub fn routes() -> Vec<Route> {
    let path = "/api/admin/entity-settings";
    vec![
        route(Method::GET, path, Access::Admin, get),
        route(Method::POST, path, Access::Admin, set),
    ]
}

async fn get(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let disabled = state.run(|store| store.disabled_entities()).await?;
    Ok(Json(
        json!({ "available": CATEGORIES, "disabled": disabled }),
    ))
}

#[derive(Deserialize)]
struct Disabled {
    #[serde(default)]
    disabled: Vec<String>,
}

async fn set(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Disabled>,
) -> ApiResult<Json<Value>> {
    let disabled = payload
        .disabled
        .into_iter()
        .map(|name| {
            CATEGORIES
                .contains(&name.as_str())
                .then(|| EntityType::new(name).ok())
                .flatten()
                .ok_or_else(|| ApiError::bad_request("unknown_category", "Unknown category."))
        })
        .collect::<ApiResult<BTreeSet<EntityType>>>()?;
    let answer = json!({ "disabled": disabled });
    let names: Vec<&str> = disabled.iter().map(EntityType::as_str).collect();
    let target = format!("off: {}", names.join(", "));
    audited(&state, &user, "entities.change", Some(target), {
        move |store, _| store.save_disabled_entities(&disabled)
    })
    .await?;
    Ok(Json(answer))
}
