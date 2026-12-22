//! A file joined to a message of a conversation: the server reads its text
//! and gives it to the page, which writes it in the message. Nothing of the
//! file is kept: see [`crate::attached`] for what is remembered of its lines.

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::Method;
use axum::Json;
use serde_json::{json, Value};

use crate::error::{ApiError, ApiResult};
use crate::files::{receive, Received, MAX_UPLOAD};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;

const EXTRACT: &str = "/api/files/extract";
/// Text of one file: the message that carries it is limited to 2 MB.
const MAX_TEXT: usize = 1024 * 1024;

pub fn routes() -> Vec<Route> {
    vec![route(Method::POST, EXTRACT, Access::User, extract).up_to(MAX_UPLOAD)]
}

async fn extract(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    form: Result<Multipart, MultipartRejection>,
) -> ApiResult<Json<Value>> {
    // Before the file is received: one in memory for each user, and the same
    // queue as the files of projects.
    let place = state.reading().place(&user.username).await;
    let Received { name, bytes, .. } = receive(form).await?;
    let file = state.read_file(name, bytes, place).await?;
    if file.text.len() > MAX_TEXT {
        return Err(ApiError::too_large());
    }
    state.attached().remember(&user.username, &file.text);
    Ok(Json(json!({ "text": file.text, "notes": file.notes })))
}
