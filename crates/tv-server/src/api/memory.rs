//! The memory of the one who asks, and of nobody else: no route takes the
//! name of a person.

use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{audited, done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Filter, Param};
use crate::memory::{shown, LONGEST_LINE};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{Line, MemoryRefusal, Store, MOST_LINES};

pub fn routes() -> Vec<Route> {
    use Access::{Admin, User};
    let one = "/api/memory/lines/{id}";
    let chat = "/api/conversations/{id}/memory";
    let policy_path = "/api/admin/memory-policy";
    vec![
        route(Method::GET, "/api/memory", User, read),
        route(Method::PUT, "/api/memory", User, turn),
        route(Method::DELETE, "/api/memory", User, erase),
        route(Method::POST, "/api/memory/lines", User, add),
        route(Method::PATCH, one, User, change),
        route(Method::DELETE, one, User, delete),
        route(Method::POST, "/api/memory/answer", User, answer),
        route(Method::GET, chat, User, in_chat),
        route(Method::POST, chat, User, look),
        route(Method::GET, policy_path, Admin, policy),
        route(Method::POST, policy_path, Admin, change_policy),
    ]
}

fn refused(refusal: MemoryRefusal) -> ApiError {
    match refusal {
        MemoryRefusal::Unknown => ApiError::not_found(),
        MemoryRefusal::Full => ApiError::conflict(
            "memory_full",
            "This memory is full. Erase a line before you add another one.",
        ),
    }
}

/// The lines of each place, the proposals apart.
async fn read(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Value>> {
    let username = user.username;
    let (memories, projects) = state
        .run(move |store| Ok((store.memories(&username)?, store.projects(&username)?)))
        .await?;
    let mut places: BTreeMap<Option<i64>, (Vec<Value>, Vec<Value>)> = BTreeMap::new();
    for line in &memories.lines {
        let (kept, proposed) = places.entry(line.project_id).or_default();
        let to = if line.proposed { proposed } else { kept };
        to.push(shown(line));
    }
    let places = places.into_iter().map(|(id, (lines, proposed))| {
        let project = projects.iter().find(|project| Some(project.id) == id);
        json!({
            "project_id": id,
            "project": project.map(|project| &project.name),
            "lines": lines,
            "proposed": proposed,
        })
    });
    Ok(Json(json!({
        "allowed": memories.allowed,
        "on": memories.on,
        "places": places.collect::<Vec<_>>(),
        // Lines of projects that are lost: unused, and not shown.
        "closed": memories.closed,
        "limits": { "lines": MOST_LINES, "characters": LONGEST_LINE },
    })))
}

#[derive(Deserialize)]
struct Switch {
    on: bool,
}

async fn turn(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(switch): Body<Switch>,
) -> Done {
    let allowed = state.run(Store::memory_allowed).await?;
    if switch.on && !allowed {
        return Err(ApiError::forbidden(
            "memory_off",
            "The memory is not open on this server. Ask your administrator.",
        ));
    }
    state
        .run(move |store| store.turn_memory(&user.username, switch.on))
        .await?;
    done()
}

#[derive(Deserialize)]
struct Which {
    /// Only the lines of the projects that are lost.
    #[serde(default)]
    closed: bool,
}

/// Always possible, whatever is switched off.
async fn erase(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Filter(which): Filter<Which>,
) -> ApiResult<Json<Value>> {
    let erased = state
        .run(move |store| store.erase_memory(&user.username, which.closed))
        .await?;
    Ok(Json(json!({ "erased": erased })))
}

#[derive(Deserialize)]
struct NewLine {
    text: String,
    /// `null`: for the conversations out of any project.
    project_id: Option<i64>,
}

async fn add(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(line): Body<NewLine>,
) -> ApiResult<Json<Value>> {
    let username = user.username.clone();
    let memories = state.run(move |store| store.memories(&username)).await?;
    if !memories.allowed || !memories.on {
        return Err(ApiError::forbidden(
            "memory_off",
            "Your memory is off. Turn it on first.",
        ));
    }
    let note = state
        .note(&user.username, &line.text, BTreeMap::new())
        .await?;
    let added = state
        .run(move |store| {
            let added = store.add_line(&user.username, line.project_id, &note)?;
            match added {
                Ok(id) => Ok(Ok(store.memory_line(&user.username, id)?)),
                Err(refusal) => Ok(Err(refusal)),
            }
        })
        .await?
        .map_err(refused)?;
    one(added)
}

fn one(line: Option<Line>) -> ApiResult<Json<Value>> {
    let line = line.ok_or_else(ApiError::not_found)?;
    Ok(Json(shown(&line)))
}

#[derive(Deserialize)]
struct NewText {
    text: String,
}

/// Corrects a line, kept or only proposed.
async fn change(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<NewText>,
) -> ApiResult<Json<Value>> {
    let username = user.username.clone();
    let line = state
        .run(move |store| store.memory_line(&username, id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    // What was sensitive in it still is.
    let mut known = line.said.known;
    known.retain(|value, _| form.text.contains(value.as_str()));
    let note = state.note(&user.username, &form.text, known).await?;
    let changed = state
        .run(move |store| store.change_line(&user.username, id, &note))
        .await?;
    one(changed)
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let deleted = state
        .run(move |store| store.delete_line(&user.username, id))
        .await?;
    if deleted {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Deserialize)]
struct Answered {
    #[serde(default)]
    keep: Vec<i64>,
    #[serde(default)]
    drop: Vec<i64>,
}

/// Keeps the lines that were proposed, or throws them away.
async fn answer(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(answered): Body<Answered>,
) -> Done {
    state
        .run(move |store| store.answer_lines(&user.username, &answered.keep, &answered.drop))
        .await?
        .map_err(refused)?;
    done()
}

/// What the memory does in a conversation: the number of lines that go with
/// its messages, `null` where it is not used, what waits for an answer, and
/// how many lines come from it.
async fn in_chat(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Value>> {
    let (memory, proposed, kept) = state
        .run(move |store| {
            let username = &user.username;
            let memory = store.conversation_memory(username, id)?;
            let place = store.conversation_reach(username, id)?;
            let place = place.and_then(|reach| reach.project_id);
            let mut proposed = store.memories(username)?.lines;
            proposed.retain(|line| line.proposed && line.project_id == place);
            Ok((memory, proposed, store.lines_from(username, id)?))
        })
        .await?;
    let (used, without) = memory.ok_or_else(ApiError::not_found)?;
    let proposed = proposed.iter().filter(|_| used.is_some());
    Ok(Json(json!({
        "used": used.as_ref().map(Vec::len),
        "without": without,
        "proposed": proposed.map(shown).collect::<Vec<_>>(),
        "kept": kept,
    })))
}

/// Looks for something to remember now, rather than once the conversation is
/// quiet.
async fn look(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Value>> {
    let username = user.username.clone();
    let (used, _) = state
        .run(move |store| store.conversation_memory(&username, id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    if used.is_none() {
        return Err(ApiError::forbidden(
            "memory_off",
            "The memory is not used in this conversation.",
        ));
    }
    let proposed = state.look(&user, id).await?;
    Ok(Json(json!({
        "proposed": proposed.iter().map(shown).collect::<Vec<_>>(),
    })))
}

async fn policy(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let allowed = state.run(Store::memory_allowed).await?;
    Ok(Json(json!({ "allowed": allowed })))
}

#[derive(Deserialize)]
struct Policy {
    allowed: bool,
}

async fn change_policy(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(policy): Body<Policy>,
) -> ApiResult<Json<Value>> {
    let allowed = policy.allowed;
    let target = Some(if allowed { "on" } else { "off" }.to_owned());
    audited(&state, &user, "memory.policy", target, move |store, _| {
        store.allow_memory(allowed)
    })
    .await?;
    Ok(Json(json!({ "allowed": allowed })))
}
