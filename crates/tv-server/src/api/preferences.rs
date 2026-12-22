use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde_json::Value;

use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;

const KEYS: [&str; 8] = [
    "display_name",
    "avatar_color",
    "avatar_emoji",
    "theme",
    "auto_preview",
    "compact_mode",
    "anonymize_default",
    "language",
];
const MAX_CHARS: usize = 200;

pub fn routes() -> Vec<Route> {
    vec![
        route(Method::GET, "/api/preferences", Access::User, get),
        route(Method::POST, "/api/preferences", Access::User, set),
    ]
}

type Preferences = BTreeMap<String, String>;

async fn get(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Preferences>> {
    let preferences = state
        .run(move |store| store.preferences(&user.username))
        .await?;
    Ok(Json(preferences))
}

/// Changes the given preferences and returns all of them.
async fn set(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<BTreeMap<String, Value>>,
) -> ApiResult<Json<Preferences>> {
    let changes = payload
        .into_iter()
        .map(|(key, value)| {
            if !KEYS.contains(&key.as_str()) {
                return Err(ApiError::bad_request(
                    "unknown_preference",
                    format!("Unknown preference: {}", key.escape_debug()),
                ));
            }
            let text = match value {
                Value::String(text) => text,
                Value::Bool(flag) => flag.to_string(),
                Value::Number(number) => number.to_string(),
                _ => {
                    return Err(ApiError::invalid_body(
                        "a preference is a text or a boolean",
                    ))
                }
            };
            if text.chars().count() > MAX_CHARS {
                return Err(ApiError::invalid_body("this preference is too long"));
            }
            Ok((key, text))
        })
        .collect::<ApiResult<Preferences>>()?;
    let preferences = state
        .run(move |store| {
            store.save_preferences(&user.username, &changes)?;
            store.preferences(&user.username)
        })
        .await?;
    Ok(Json(preferences))
}
