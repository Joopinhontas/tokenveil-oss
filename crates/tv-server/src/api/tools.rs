//! The tools of the conversations: what the administrator opens, what a user
//! turns on, and the program that a page runs for a reply.

use axum::extract::State;
use axum::http::{header, Method};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{audited, done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::Store;
use crate::tools::code::Report;
use crate::tools::python::FRAME;
use crate::tools::search::{parse_address, search};
use crate::tools::{Choice, ChoiceChange, Policy};

/// Longest name that a page may give itself.
const PAGE: usize = 64;

pub fn routes() -> Vec<Route> {
    let policy = "/api/admin/tools";
    let choice = "/api/conversations/{id}/tools";
    vec![
        route(Method::GET, policy, Access::Admin, get_policy),
        route(Method::POST, policy, Access::Admin, set_policy),
        route(
            Method::POST,
            "/api/admin/tools/test-search",
            Access::Admin,
            test_search,
        ),
        route(Method::GET, choice, Access::User, get_choice),
        route(Method::PUT, choice, Access::User, set_choice),
        route(
            Method::POST,
            "/api/conversations/{id}/calls/{step}",
            Access::User,
            report,
        ),
        // The same for everybody, and nothing in it is private.
        route(Method::GET, "/api/python/frame", Access::Public, frame),
        route(
            Method::GET,
            "/api/python/{version}/{file}",
            Access::User,
            python_file,
        ),
    ]
}

fn described(state: &ServerState, policy: &Policy) -> Value {
    let mut described = json!(policy);
    // Whether Python is installed beside the server.
    described["code_ready"] = json!(state.python().is_some());
    described
}

async fn get_policy(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let policy = state.run(Store::tool_policy).await?;
    Ok(Json(described(&state, &policy)))
}

/// The address as it will be used.
fn checked(address: &str) -> ApiResult<url::Url> {
    parse_address(address).ok_or_else(|| {
        ApiError::bad_request(
            "invalid_address",
            "Type the address of the search server, such as https://search.example.com.",
        )
    })
}

async fn set_policy(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(mut policy): Body<Policy>,
) -> ApiResult<Json<Value>> {
    let address = policy.web_address.as_deref().map(str::trim);
    policy.web_address = match address.filter(|address| !address.is_empty()) {
        Some(address) => Some(checked(address)?.to_string()),
        None => None,
    };
    let on = |on| if on { "on" } else { "off" };
    let target = format!(
        "web: {} ({}, provider {}), code: {}",
        on(policy.web),
        policy.web_address.as_deref().unwrap_or("no address"),
        on(policy.web_provider),
        on(policy.code)
    );
    let answer = described(&state, &policy);
    audited(&state, &user, "tools.change", Some(target), {
        move |store, _| store.save_tool_policy(&policy)
    })
    .await?;
    Ok(Json(answer))
}

#[derive(Deserialize)]
struct Candidate {
    address: String,
}

/// Searches one harmless word, to check an address before it is saved.
async fn test_search(
    State(state): State<ServerState>,
    Body(candidate): Body<Candidate>,
) -> ApiResult<Json<Value>> {
    let address = checked(&candidate.address)?;
    match search(&state.web_client()?, &address, "wikipedia").await {
        Ok(found) => Ok(Json(json!({ "results": found.len() }))),
        Err(trouble) => Err(ApiError::bad_gateway(trouble.code(), trouble.explained())),
    }
}

async fn get_choice(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Choice>> {
    let choice = state
        .run(move |store| store.tool_choice(&user.username, id))
        .await?;
    choice.map(Json).ok_or_else(ApiError::not_found)
}

async fn set_choice(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(choice): Body<ChoiceChange>,
) -> Done {
    let known = state
        .run(move |store| store.choose_tools(&user.username, id, &choice))
        .await?;
    if known {
        done()
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Deserialize)]
struct PageReport {
    /// Tells the windows of one user apart.
    page: String,
    #[serde(flatten)]
    report: Report,
}

/// What the page of the asker says about the program it runs.
async fn report(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param((id, step)): Param<(i64, i64)>,
    Body(sent): Body<PageReport>,
) -> Done {
    if sent.page.is_empty() || sent.page.len() > PAGE {
        return Err(ApiError::invalid_body("page"));
    }
    let username = user.username.clone();
    let reach = state
        .run(move |store| store.conversation_reach(&username, id))
        .await?;
    reach.ok_or_else(ApiError::not_found)?;
    let room = state.live().known(id);
    let gone = || ApiError::gone("This program is not waited for any more.");
    let room = room.ok_or_else(gone)?;
    room.opened(&user.username, step).await;
    room.report(&user.username, step, &sent.page, sent.report)?;
    done()
}

/// The isolated document where Python runs: see [`FRAME`].
async fn frame() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, &FRAME.policy),
            // Only the pages of this server may hold it.
            (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
        ],
        FRAME.html.as_str(),
    )
}

/// A file of Python for the page, which hands it over to the isolated frame.
async fn python_file(
    State(state): State<ServerState>,
    Param((version, file)): Param<(String, String)>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        let python = state
            .python()
            .filter(|python| python.version() == version)?;
        let (bytes, media) = python.read(&file)?;
        Some((bytes, media.to_owned()))
    });
    match read.await {
        Ok(Some((bytes, media))) => (
            [
                (header::CONTENT_TYPE, media.as_str()),
                // The address holds the version, the content never changes.
                (
                    header::CACHE_CONTROL,
                    "private, max-age=31536000, immutable",
                ),
            ],
            bytes,
        )
            .into_response(),
        _ => ApiError::not_found().into_response(),
    }
}
