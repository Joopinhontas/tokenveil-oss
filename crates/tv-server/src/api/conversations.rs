use std::collections::BTreeSet;

use axum::extract::State;
use axum::http::{HeaderMap, Method};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use tv_core::Session;

use super::projects::refused;
use super::shares::readable;
use super::{audited, done, Done};
use crate::auth::session::token;
use crate::chat::{shown, source_of, yes, Answer, NewMessage, Started};
use crate::connection::Connection;
use crate::draft::Place;
use crate::error::{ApiError, ApiResult};
use crate::follow::{follow, Pass, Reader};
use crate::json::{Body, Filter, Param};
use crate::projects::Knowledge;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{
    Conversation, ConversationChange, DbError, LeftOut, Marks, Store, Thread, User,
};

/// The front end shows its own translation of this title.
const UNTITLED: &str = "Nouvelle conversation";
const MAX_TITLE_CHARS: usize = 80;

pub fn routes() -> Vec<Route> {
    use Access::User;
    let one = "/api/conversations/{id}";
    let messages_path = "/api/conversations/{id}/messages";
    vec![
        route(Method::GET, "/api/conversations", User, list),
        route(Method::POST, "/api/conversations", User, create),
        route(Method::PATCH, one, User, change),
        route(Method::DELETE, one, User, delete),
        route(Method::GET, messages_path, User, messages),
        route(Method::POST, messages_path, User, send),
        route(
            Method::POST,
            "/api/conversations/{id}/messages/stream",
            User,
            stream,
        ),
        route(
            Method::POST,
            "/api/conversations/{id}/anonymize-preview",
            User,
            preview,
        ),
        route(Method::GET, "/api/conversations/{id}/events", User, events),
        route(Method::POST, "/api/conversations/{id}/stop", User, stop),
        route(Method::POST, "/api/conversations/{id}/read", User, read),
        route(Method::POST, "/api/conversations/{id}/typing", User, typing),
    ]
}

async fn list(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Vec<Conversation>>> {
    let conversations = state
        .run(move |store| store.conversations(&user.username))
        .await?;
    Ok(Json(conversations))
}

#[derive(Deserialize)]
struct NewConversation {
    title: Option<String>,
    project_id: Option<i64>,
    /// Off: the memory of its author is neither read nor completed in it.
    #[serde(default = "yes")]
    memory: bool,
}

fn shorten(title: &str) -> String {
    title.trim().chars().take(MAX_TITLE_CHARS).collect()
}

async fn create(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(payload): Body<NewConversation>,
) -> ApiResult<Json<Value>> {
    let title = payload.title.as_deref().map(shorten);
    let title = title.filter(|title| !title.is_empty() && title != UNTITLED);
    let untitled = title.is_none();
    let title = title.unwrap_or_else(|| UNTITLED.into());
    let shown = title.clone();
    let id = state
        .run(move |store| {
            store.create_conversation(
                &user.username,
                &title,
                untitled,
                payload.project_id,
                payload.memory,
            )
        })
        .await?
        .map_err(refused)?;
    Ok(Json(
        json!({ "id": id, "title": shown, "project_id": payload.project_id,
            "without_memory": !payload.memory }),
    ))
}

#[derive(Deserialize)]
struct ChangeForm {
    title: Option<String>,
    favorite: Option<bool>,
    /// Absent: no change. `null`: out of any project.
    #[serde(default, deserialize_with = "present")]
    project_id: Option<Option<i64>>,
    /// Opens the conversation to everybody who may use its project, or closes
    /// it again.
    shared: Option<bool>,
    /// Whether the memory of its author is used in it.
    memory: Option<bool>,
}

fn present<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::deserialize(from).map(Some)
}

async fn change(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<ChangeForm>,
) -> Done {
    let title = form.title.as_deref().map(shorten);
    if title.as_ref().is_some_and(String::is_empty) {
        return Err(ApiError::bad_request("empty_title", "The title is empty."));
    }
    let change = ConversationChange {
        title,
        favorite: form.favorite,
        project: form.project_id,
        shared: form.shared,
        memory: form.memory,
    };
    let event = match form.shared {
        Some(true) => Some("conversation.share"),
        Some(false) => Some("conversation.close"),
        None => None,
    };
    // A reply that was asked for in private must not end in public. Only who
    // may open the conversation takes the place of a reply: anybody else is
    // refused below, without learning what happens in it or holding it up.
    let username = user.username.clone();
    let keeps = form.shared == Some(true)
        && state
            .run(move |store| store.conversation_reach(&username, id))
            .await?
            .is_some_and(|reach| reach.keeper);
    let _slot = if keeps {
        Some(state.live().room(id).claim(&user.username, false).await?)
    } else {
        None
    };
    let apply =
        move |store: &Store, username: &str| store.change_conversation(username, id, &change);
    let changed = match event {
        Some(event) => {
            let target = Some(format!("conversation {id}"));
            audited(&state, &user, event, target, apply).await?
        }
        None => state.run(move |store| apply(store, &user.username)).await?,
    };
    changed.map_err(refused)?;
    if let Some(room) = state.live().known(id) {
        room.news();
    }
    done()
}

#[derive(Deserialize)]
struct Along {
    /// Also erases the lines of the memory that come from it.
    #[serde(default)]
    memory: bool,
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Filter(along): Filter<Along>,
) -> Done {
    state
        .run(move |store| store.delete_conversation(&user.username, id, along.memory))
        .await?
        .map_err(refused)?;
    done()
}

/// Messages with their real values, and as the provider saw them.
async fn messages(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Vec<Value>>> {
    let messages = state
        .run(move |store| {
            let thread = store.thread(&user.username, id, 0)?;
            thread
                .map(|thread| described(store, &user.username, &thread))
                .transpose()
        })
        .await?;
    messages.map(Json).ok_or_else(ApiError::not_found)
}

/// The messages of a conversation as one of its readers receives them.
pub fn described(store: &Store, username: &str, thread: &Thread) -> Result<Vec<Value>, DbError> {
    let used = thread.messages.iter().filter_map(|m| m.knowledge.as_ref());
    let items: BTreeSet<i64> = used.flat_map(|u| u.items.iter().map(|i| i.0)).collect();
    let items: Vec<i64> = items.into_iter().collect();
    let names = store.item_names(username, &items)?;
    let tokens = if thread.reach.joint {
        readable(&thread.session)?["value_to_token"].take()
    } else {
        Value::Null
    };
    let messages = thread.messages.iter().map(|message| {
        let mine = message.author.eq_ignore_ascii_case(username);
        let mut shown = json!({
            "id": message.id,
            "role": if message.from_user { "user" } else { "assistant" },
            "author": message.author,
            // As the model knows them.
            "author_anonymized": message.from_user.then(|| tokens.get(&message.author)),
            "content": shown(message, &thread.session),
            "anonymized_content": message.content,
            "clear": message.clear,
            "created_at": message.created_at,
            "provider": message.provider,
            "model": message.model,
            "source": message.connection_id.map(source_of),
            "steps": message.steps.iter().map(|step| step.shown(&thread.session))
                .collect::<Vec<_>>(),
            "knowledge": message.knowledge.as_ref()
                .map(|used| Knowledge::new(used, |id| names.get(&id).cloned())),
        });
        tell(&mut shown, &message.marks, mine);
        shown
    });
    Ok(messages.collect())
}

/// Adds what the reader must know of a message. The memory of somebody is
/// nobody else's business: not even whether it was used.
fn tell(shown: &mut Value, marks: &Marks, mine: bool) {
    shown["truncated"] = json!(marks.truncated);
    shown["without_tools"] = json!(marks.left_out == Some(LeftOut::Tools));
    shown["without_connectors"] = json!(marks.left_out == Some(LeftOut::Connectors));
    shown["memory"] = json!(if mine { marks.memory } else { 0 });
}

/// What the one who asked receives once the reply is over.
fn finished(started: &Started, answer: &Answer) -> Value {
    let mut told = json!({
        "provider": started.provider,
        "model": started.model,
        "source": started.source,
        "connection": started.connection,
        "knowledge": started.knowledge,
        "steps": &*answer.steps,
    });
    tell(&mut told, &answer.marks, true);
    if !started.heard.is_empty() {
        told["remember"] = started.heard.shown();
    }
    told
}

#[derive(Deserialize)]
struct Preview {
    content: String,
    /// Project of the conversation to come. Only read for conversation 0: a
    /// stored one already has its project.
    project_id: Option<i64>,
    /// The same, for the memory.
    #[serde(default = "yes")]
    memory: bool,
}

/// What would be sent, without storing anything. Conversation 0 stands for a
/// conversation that does not exist yet.
async fn preview(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(payload): Body<Preview>,
) -> ApiResult<Json<Value>> {
    let username = user.username.clone();
    let (history, mut session, place, memory) = if id == 0 {
        let place = Place {
            project: payload.project_id,
            joint: false,
        };
        let memory = if payload.memory {
            state
                .run(move |store| store.memory_to_come(&username, place.project))
                .await?
        } else {
            None
        };
        (Vec::new(), Session::new(), place, memory)
    } else {
        let (thread, memory) = state
            .run(move |store| {
                let memory = store.conversation_memory(&username, id)?;
                let memory = memory.and_then(|memory| memory.0);
                Ok((store.thread(&username, id, 0)?, memory))
            })
            .await?;
        let thread = thread.ok_or_else(ApiError::not_found)?;
        let place = Place {
            project: thread.reach.project_id,
            joint: thread.reach.joint,
        };
        (thread.messages, thread.session, place, memory)
    };
    let draft = state
        .draft(
            &user,
            place,
            memory,
            &history,
            &session,
            payload.content,
            true,
        )
        .await?;
    let masked = tokio::task::spawn_blocking(move || draft.mask(&mut session))
        .await
        .map_err(ApiError::internal)??;
    Ok(Json(json!({
        "anonymized": masked.question,
        "author_anonymized": masked.author(),
    })))
}

/// The right of a session to receive a conversation from now on.
async fn pass(state: &ServerState, headers: &HeaderMap, user: &User, id: i64) -> ApiResult<Pass> {
    let token = token(headers).ok_or_else(ApiError::unauthorized)?;
    let mut pass = Pass::new(state, &user.username, id, Some(token));
    if pass.holds().await {
        Ok(pass)
    } else {
        Err(ApiError::not_found())
    }
}

async fn send(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    headers: HeaderMap,
    Body(message): Body<NewMessage>,
) -> ApiResult<Json<Value>> {
    let (content, wait) = (message.content.clone(), message.wait);
    let token = token(&headers);
    let mut pass = Pass::new(&state, &user.username, id, token);
    let mut started = state.send_message(&user, id, message).await?;
    if !wait && started.outlives_its_asker() {
        return Ok(Json(json!({
            "id": started.question_id,
            "user_message_anonymized": started.question,
        })));
    }
    let answer = tokio::select! {
        biased;
        () = pass.lost() => return Err(ApiError::not_found()),
        answer = started.answer() => answer?,
    };
    if !pass.still().await {
        return Err(ApiError::not_found());
    }
    let mut told = finished(&started, &answer);
    told["user_message"] = json!(content);
    told["user_message_anonymized"] = json!(started.question);
    told["author_anonymized"] = json!(started.author);
    told["assistant_message"] = json!(answer.text);
    told["assistant_message_anonymized"] = json!(answer.masked);
    Ok(Json(told))
}

async fn stream(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    headers: HeaderMap,
    Body(message): Body<NewMessage>,
) -> ApiResult<impl IntoResponse> {
    let anonymize = message.anonymize;
    let seat = state.live().sit(&user.username)?;
    let pass = Pass::new(&state, &user.username, id, token(&headers));
    let started = state.send_message(&user, id, message).await?;
    let right = Some((pass, seat));
    Ok(
        started.events(right, move |started: &Started, answer: &Answer| {
            let mut told = finished(started, answer);
            told["done"] = json!(true);
            told["text"] = json!(answer.text);
            told["text_anonymized"] = json!(answer.masked);
            told["user_message_anonymized"] = json!(anonymize.then_some(&started.question));
            told
        }),
    )
}

#[derive(Deserialize)]
struct Since {
    /// Last message that the client has.
    #[serde(default)]
    after: i64,
}

/// Follows a conversation: see [`follow`].
async fn events(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Filter(since): Filter<Since>,
    connection: Option<Extension<Connection>>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let pass = pass(&state, &headers, &user, id).await?;
    let seat = state.live().sit(&user.username)?;
    // A browser that comes back by itself only sends this header.
    let last = headers.get("last-event-id");
    let last = last.and_then(|id| id.to_str().ok()?.parse().ok());
    let after = last.unwrap_or(since.after);
    let room = state.live().room(id);
    let reader = Reader {
        username: user.username,
        seat,
        connection: connection.map(|Extension(connection)| connection),
        after,
    };
    Ok(follow(&state, reader, pass, room))
}

/// Stops the reply being written. What was received of it stays.
async fn stop(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let username = user.username.clone();
    let reach = state
        .run(move |store| store.conversation_reach(&username, id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    if let Some(room) = state.live().known(id) {
        if !room.stop(&user.username, reach.keeper) {
            return Err(ApiError::forbidden(
                "not_allowed",
                "Only the one who asked for this answer may stop it, or the author of the \
                 conversation.",
            ));
        }
    }
    done()
}

#[derive(Deserialize)]
struct Seen {
    /// Last message that the user has seen.
    up_to: i64,
}

async fn read(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(seen): Body<Seen>,
) -> Done {
    let found = state
        .run(move |store| store.read_conversation(&user.username, id, seen.up_to))
        .await?;
    if found {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

/// Tells the others that the user is writing a message, for a few seconds.
async fn typing(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let username = user.username.clone();
    let reach = state
        .run(move |store| store.conversation_reach(&username, id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    // Nobody to tell when the room is empty.
    if let Some(room) = state.live().known(id).filter(|_| reach.shared) {
        room.types(&user.username);
    }
    done()
}
