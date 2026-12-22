//! Knowledge of a project. The shapes are in `docs/projects.md`.

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::projects::{line, recorded, refused};
use super::{done, Done};
use crate::error::{ApiError, ApiResult};
use crate::files::{receive, Received, MAX_UPLOAD};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{Item, NewItem, User};

const MAX_NAME: usize = 200;
/// Text of one item.
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// JSON may write a character with six bytes.
const MAX_BODY: usize = 12 * 1024 * 1024;

pub fn routes() -> Vec<Route> {
    use Access::User;
    let items = "/api/projects/{id}/items";
    let files = "/api/projects/{id}/files";
    let one = "/api/projects/{id}/items/{item}";
    vec![
        route(Method::GET, items, User, list),
        route(Method::POST, items, User, add).up_to(MAX_BODY),
        route(Method::POST, files, User, upload).up_to(MAX_UPLOAD),
        route(Method::GET, one, User, read),
        route(Method::PATCH, one, User, change).up_to(MAX_BODY),
        route(Method::DELETE, one, User, delete),
    ]
}

async fn list(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Vec<Item>>> {
    let items = state.run(move |store| store.items(&user.username, id));
    items.await?.map(Json).map_err(refused)
}

#[derive(Deserialize)]
struct PastedText {
    name: String,
    content: String,
}

async fn add(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<PastedText>,
) -> ApiResult<Json<Item>> {
    let item = NewItem {
        kind: "text",
        size: form.content.len(),
        name: form.name,
        content: form.content,
    };
    store_item(&state, &user, id, item).await.map(Json)
}

/// Keeps the text of a file. The file itself is forgotten.
async fn upload(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> ApiResult<Json<Value>> {
    // Before the file is received and read.
    let username = user.username.clone();
    state
        .run(move |store| store.may_edit_project(&username, id))
        .await?
        .map_err(refused)?;
    // Before the file is received too: one file of 20 MiB in memory for each
    // user, however many they send together.
    let place = state.reading().place(&user.username).await;
    let Received { name, bytes, .. } = receive(form).await?;
    let size = bytes.len();
    let file = state.read_file(name.clone(), bytes, place).await?;
    let item = NewItem {
        kind: "file",
        name,
        content: file.text,
        size,
    };
    let item = store_item(&state, &user, id, item).await?;
    let mut answer = serde_json::to_value(item).map_err(ApiError::internal)?;
    answer["notes"] = serde_json::to_value(file.notes).map_err(ApiError::internal)?;
    Ok(Json(answer))
}

fn item_name(text: &str) -> ApiResult<String> {
    let name = line(text, MAX_NAME, "name")?;
    if name.is_empty() {
        return Err(ApiError::bad_request("empty_name", "Give it a name."));
    }
    Ok(name)
}

fn check_content(text: &str) -> ApiResult<()> {
    if text.trim().is_empty() {
        return Err(ApiError::bad_request(
            "empty_item",
            "There is no text in it.",
        ));
    }
    if text.len() > MAX_BYTES {
        return Err(ApiError::too_large());
    }
    Ok(())
}

async fn store_item(
    state: &ServerState,
    user: &User,
    project: i64,
    mut item: NewItem,
) -> ApiResult<Item> {
    item.name = item_name(&item.name)?;
    check_content(&item.content)?;
    let item = recorded(
        state,
        user,
        "project.item.add",
        project,
        move |store, user| store.add_item(user, project, &item),
    )
    .await?;
    state.analyse_ahead(&user.username, project, item.id);
    Ok(item)
}

async fn read(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param((id, item)): Param<(i64, i64)>,
) -> ApiResult<Json<Value>> {
    let (item, content) = state
        .run(move |store| store.item(&user.username, id, item))
        .await?
        .map_err(refused)?;
    let mut answer = serde_json::to_value(item).map_err(ApiError::internal)?;
    answer["content"] = json!(content);
    Ok(Json(answer))
}

#[derive(Deserialize)]
struct ItemChange {
    name: Option<String>,
    content: Option<String>,
}

async fn change(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param((id, item)): Param<(i64, i64)>,
    Body(form): Body<ItemChange>,
) -> ApiResult<Json<Item>> {
    let name = form.name.as_deref().map(item_name).transpose()?;
    form.content.as_deref().map(check_content).transpose()?;
    let content = form.content;
    let event = "project.item.change";
    let changed = recorded(&state, &user, event, id, move |store, user| {
        store.change_item(user, id, item, name.as_deref(), content.as_deref())
    })
    .await?;
    state.analyse_ahead(&user.username, id, item);
    Ok(Json(changed))
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param((id, item)): Param<(i64, i64)>,
) -> Done {
    recorded(
        &state,
        &user,
        "project.item.delete",
        id,
        move |store, user| store.delete_item(user, id, item),
    )
    .await?;
    done()
}
