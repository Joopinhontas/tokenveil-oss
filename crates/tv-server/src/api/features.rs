//! What this server can do, so that the pages never try a route to find out.

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde_json::{json, Value};

use crate::error::ApiResult;
use crate::routes::{route, Access, Route};
use crate::state::ServerState;

pub fn routes() -> Vec<Route> {
    vec![route(Method::GET, "/api/features", Access::User, features)]
}

async fn features(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let (tools, connectors, memory) = state
        .run(|store| {
            let connectors = store.connectors()?;
            let open = connectors.iter().any(|connector| connector.enabled);
            Ok((store.tool_policy()?, open, store.memory_allowed()?))
        })
        .await?;
    Ok(Json(json!({
        // Files joined to a message.
        "chat_files": state.reader().is_some(),
        // Files added to a project.
        "project_files": state.reader().is_some(),
        // Files masked to be given to an AI in another tab, and put back.
        "share_files": state.reader().is_some(),
        // Whether anybody may turn their memory on.
        "memory": memory,
        // What an employee may turn on in a conversation.
        "tools": {
            "web": tools.web && (tools.web_provider || tools.web_address.is_some()),
            "code": tools.code && state.python().is_some(),
            "connectors": connectors,
            // Where the page finds the files that it hands over to the frame.
            "python": state.python().map(|python| json!({
                "version": python.version(),
                "files": python.files().collect::<Vec<_>>(),
            })),
        },
    })))
}
