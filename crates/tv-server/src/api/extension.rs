//! Chat for code editors, which keep the conversation themselves.

use axum::extract::State;
use axum::http::Method;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::access::Wanted;
use crate::chat::{yes, Answer, Started};
use crate::crypto::token_digest;
use crate::error::{ApiError, ApiResult};
use crate::json::Body;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::User;

pub fn routes() -> Vec<Route> {
    let stream_path = "/api/extension/chat/stream";
    vec![
        route(Method::GET, "/api/extension/meta", Access::User, meta),
        route(Method::POST, "/api/extension/chat", Access::ApiKey, chat),
        route(Method::POST, stream_path, Access::ApiKey, stream),
    ]
}

/// The extension itself is not part of this server.
async fn meta() -> Json<Value> {
    Json(json!({ "version": "", "available": false, "filename": "" }))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    User,
    Assistant,
}

#[derive(Deserialize)]
struct Message {
    role: Role,
    content: String,
}

#[derive(Deserialize)]
struct Chat {
    messages: Vec<Message>,
    /// Content of the open file.
    #[serde(default)]
    context: String,
    #[serde(default = "yes")]
    anonymize: bool,
    /// Keeps the same tokens from one call to the next.
    conversation_id: Option<String>,
    #[serde(flatten)]
    wanted: Wanted,
}

async fn start(state: &ServerState, user: &User, chat: Chat) -> ApiResult<Started> {
    let texts: Vec<(bool, String)> = chat
        .messages
        .into_iter()
        .map(|message| (matches!(message.role, Role::User), message.content))
        .collect();
    if !matches!(texts.last(), Some((true, _))) {
        return Err(ApiError::invalid_body(
            "the last message must be the user's",
        ));
    }
    let context = (!chat.context.is_empty())
        .then(|| format!("[Current file]\n```\n{}\n```\n\n", chat.context));
    // The user is part of the name: two users never share a mapping.
    // It goes with the account: see `Store::delete_user`.
    let memory = chat.conversation_id.filter(|id| !id.is_empty()).map(|id| {
        let owner = tv_core::sessions_of("extension", &user.username);
        format!("{owner}{}", token_digest(&id))
    });
    state
        .relay(user, &chat.wanted, texts, context, chat.anonymize, memory)
        .await
}

async fn chat(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Chat>,
) -> ApiResult<Json<Value>> {
    let mut started = start(&state, &user, payload).await?;
    let answer = started.answer().await?;
    Ok(Json(json!({
        "role": "assistant",
        "content": answer.text,
        "content_anonymized": answer.masked,
    })))
}

async fn stream(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<Chat>,
) -> ApiResult<impl IntoResponse> {
    let anonymize = payload.anonymize;
    let started = start(&state, &user, payload).await?;
    Ok(
        started.events(None, move |started: &Started, answer: &Answer| {
            json!({
                "done": true,
                "text": answer.text,
                "text_anonymized": answer.masked,
                "user_message_anonymized": anonymize.then_some(&started.question),
                "mapping": answer.mapping,
            })
        }),
    )
}
