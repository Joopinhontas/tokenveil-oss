//! Projects, their members, and the rules set by the administrator. The shapes
//! are in `docs/projects.md`.

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::Value;

use super::{audited, done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{
    Conversation, DbError, Project, ProjectChange, ProjectRefusal, ProjectRules, Store, User,
};

const MAX_NAME: usize = 80;
const MAX_DESCRIPTION: usize = 500;
const MAX_INSTRUCTIONS: usize = 20_000;

pub fn routes() -> Vec<Route> {
    use Access::{Admin, User};
    let base = "/api/projects";
    let one = "/api/projects/{id}";
    let rules = "/api/admin/projects-policy";
    vec![
        route(Method::GET, base, User, list),
        route(Method::POST, base, User, create),
        route(Method::GET, one, User, read),
        route(Method::PATCH, one, User, change),
        route(Method::DELETE, one, User, delete),
        route(Method::GET, "/api/projects/{id}/chats", User, chats),
        route(Method::GET, rules, Admin, policy),
        route(Method::POST, rules, Admin, change_policy),
    ]
}

pub fn refused(refusal: ProjectRefusal) -> ApiError {
    match refusal {
        ProjectRefusal::Unknown => ApiError::not_found(),
        ProjectRefusal::ReadOnly => {
            ApiError::forbidden("not_allowed", "You can use this but not make this change.")
        }
        ProjectRefusal::Full => {
            ApiError::conflict("project_full", "There is no room left for this.")
        }
        ProjectRefusal::UnknownUser => ApiError::bad_request(
            "unknown_user",
            "One of the names does not belong to anybody here.",
        ),
        ProjectRefusal::SharingOff => ApiError::forbidden(
            "sharing_off",
            "The administrator turned project sharing off.",
        ),
        ProjectRefusal::OwnerStays => ApiError::conflict(
            "owner_cannot_leave",
            "This project is yours: give it to somebody else before you leave it.",
        ),
        ProjectRefusal::OpenToAll => ApiError::conflict(
            "shared_with_everyone",
            "This project is open to everyone here, so it cannot be left.",
        ),
        ProjectRefusal::ChatShared => ApiError::conflict(
            "conversation_shared",
            "Several people wrote in this conversation: it stays where they could read it.",
        ),
        ProjectRefusal::NothingToShare => ApiError::conflict(
            "project_not_shared",
            "Nobody else can open the project of this conversation. Share the project first.",
        ),
        ProjectRefusal::OwnsShared(count) => ApiError::conflict(
            "shared_projects",
            format!(
                "Projects of this account that others use: {count}. Give them to somebody \
                 else, or stop sharing them, before you delete the account."
            ),
        )
        .counting("projects", count),
    }
}

/// Runs a change of a project and records who made it. The audit log holds the
/// number of the project: its name is user text.
pub async fn recorded<T: Send + 'static>(
    state: &ServerState,
    user: &User,
    event: &'static str,
    id: i64,
    change: impl FnOnce(&Store, &str) -> Result<Result<T, ProjectRefusal>, DbError> + Send + 'static,
) -> ApiResult<T> {
    audited(
        state,
        user,
        event,
        Some(format!("project {id}")),
        |store, username| change(store, username),
    )
    .await?
    .map_err(refused)
}

/// One line of text.
pub fn line(text: &str, max: usize, what: &'static str) -> ApiResult<String> {
    let text: String = text
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    limited(text, max, what)
}

fn limited(text: String, max: usize, what: &'static str) -> ApiResult<String> {
    if text.chars().count() > max {
        return Err(ApiError::bad_request(
            "field_too_long",
            format!("The {what} is limited to {max} characters."),
        ));
    }
    Ok(text)
}

fn name(text: &str) -> ApiResult<String> {
    let name = line(text, MAX_NAME, "name")?;
    if name.is_empty() {
        return Err(ApiError::bad_request("empty_name", "Give it a name."));
    }
    Ok(name)
}

fn instructions(text: &str) -> ApiResult<String> {
    limited(
        text.trim().to_owned(),
        MAX_INSTRUCTIONS,
        "instructions text",
    )
}

async fn list(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Vec<Project>>> {
    let projects = state.run(move |store| store.projects(&user.username));
    Ok(Json(projects.await?))
}

async fn detail(state: &ServerState, user: &User, id: i64) -> ApiResult<Json<Value>> {
    let username = user.username.clone();
    let (project, limit) = state
        .run(move |store| {
            Ok((
                store.project(&username, id)?,
                store.project_rules()?.knowledge_tokens,
            ))
        })
        .await?;
    let (project, instructions) = project.ok_or_else(ApiError::not_found)?;
    let mut answer = serde_json::to_value(project).map_err(ApiError::internal)?;
    answer["instructions"] = instructions.into();
    answer["knowledge_tokens"] = limit.into();
    Ok(Json(answer))
}

#[derive(Deserialize)]
struct NewProject {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    instructions: String,
}

async fn create(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<NewProject>,
) -> ApiResult<Json<Value>> {
    let name = name(&form.name)?;
    let description = limited(
        form.description.trim().into(),
        MAX_DESCRIPTION,
        "description",
    )?;
    let instructions = instructions(&form.instructions)?;
    let username = user.username.clone();
    let id = state
        .run(move |store| store.create_project(&username, &name, &description, &instructions))
        .await?
        .map_err(refused)?;
    detail(&state, &user, id).await
}

async fn read(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Value>> {
    detail(&state, &user, id).await
}

#[derive(Deserialize)]
struct Change {
    name: Option<String>,
    description: Option<String>,
    instructions: Option<String>,
    archived: Option<bool>,
    starred: Option<bool>,
}

async fn change(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(form): Body<Change>,
) -> ApiResult<Json<Value>> {
    let description = form.description.map(|text| text.trim().to_owned());
    let change = ProjectChange {
        name: form.name.as_deref().map(name).transpose()?,
        description: description
            .map(|text| limited(text, MAX_DESCRIPTION, "description"))
            .transpose()?,
        instructions: form.instructions.as_deref().map(instructions).transpose()?,
        archived: form.archived,
        starred: form.starred,
    };
    let username = user.username.clone();
    state
        .run(move |store| store.change_project(&username, id, &change))
        .await?
        .map_err(refused)?;
    detail(&state, &user, id).await
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    recorded(&state, &user, "project.delete", id, move |store, user| {
        store.delete_project(user, id)
    })
    .await?;
    done()
}

/// Conversations of the one who asks, and those that the others share.
async fn chats(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Vec<Conversation>>> {
    let chats = state.run(move |store| store.project_conversations(&user.username, id));
    chats.await?.map(Json).map_err(refused)
}

async fn policy(State(state): State<ServerState>) -> ApiResult<Json<ProjectRules>> {
    Ok(Json(state.run(Store::project_rules).await?))
}

#[derive(Deserialize)]
struct RulesForm {
    sharing: Option<bool>,
    knowledge_tokens: Option<usize>,
}

async fn change_policy(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(form): Body<RulesForm>,
) -> ApiResult<Json<ProjectRules>> {
    let limits = 1_000..=1_000_000;
    if form
        .knowledge_tokens
        .is_some_and(|limit| !limits.contains(&limit))
    {
        return Err(ApiError::bad_request(
            "bad_limit",
            "The limit is between 1,000 and 1,000,000 tokens.",
        ));
    }
    let changed = [
        form.sharing
            .map(|on| format!("sharing {}", if on { "on" } else { "off" })),
        form.knowledge_tokens.map(|limit| format!("{limit} tokens")),
    ];
    let target = changed.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let rules = audited(
        &state,
        &user,
        "projects.policy",
        Some(target),
        move |store, _| store.change_project_rules(form.sharing, form.knowledge_tokens),
    );
    rules.await?.map(Json).map_err(refused)
}
