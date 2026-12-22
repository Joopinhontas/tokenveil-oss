//! Lists of protected terms: clients, projects, sites. They are sensitive in
//! themselves: only administrators reach them, the terms of a stored list are
//! never sent back, and the audit log gets numbers.

use std::collections::HashSet;

use axum::extract::State;
use axum::http::Method;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{audited, done, Done};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::protected::directory::Choice;
use crate::protected::{self, Preview, MAX_TERMS};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{ListTerms, Store};

/// A spreadsheet of a hundred thousand lines.
const MAX_BODY: usize = 12 * 1024 * 1024;
const MAX_LISTS: usize = 100;

pub fn routes() -> Vec<Route> {
    use Access::Admin;
    let base = "/api/admin/term-lists";
    let one = "/api/admin/term-lists/{id}";
    let preview_path = "/api/admin/term-lists/preview";
    let directory_path = "/api/admin/term-lists/directory";
    vec![
        route(Method::GET, base, Admin, list),
        route(Method::POST, base, Admin, add).up_to(MAX_BODY),
        route(Method::POST, preview_path, Admin, preview).up_to(MAX_BODY),
        route(Method::PUT, directory_path, Admin, choose_directory),
        route(Method::PUT, one, Admin, replace).up_to(MAX_BODY),
        route(Method::DELETE, one, Admin, delete),
    ]
}

async fn list(State(state): State<ServerState>) -> ApiResult<Json<Value>> {
    let directory = state.directory().await?;
    let available = directory.is_some_and(|directory| directory.can_look_up());
    let (lists, choice, report) = state
        .run(|store| {
            Ok((
                store.term_lists()?,
                store.directory_choice()?,
                store.watch_report()?,
            ))
        })
        .await?;
    Ok(Json(json!({
        "lists": lists,
        "directory": {
            "available": available,
            "people": choice.people,
            "groups": choice.groups,
            "failure": report.names_failure,
        },
    })))
}

/// A pasted text or the content of a file.
#[derive(Deserialize)]
struct Import {
    #[serde(default)]
    name: String,
    text: String,
    /// Category of the lines without one.
    #[serde(default)]
    category: String,
    /// Dangerous terms that the administrator wants all the same.
    #[serde(default)]
    keep: HashSet<String>,
}

impl Import {
    async fn read(self) -> ApiResult<(String, ListTerms, Preview)> {
        let name = self.name.trim().to_owned();
        if name.chars().count() > 100 {
            return Err(ApiError::bad_request(
                "invalid_name",
                "The name of a list has at most 100 characters.",
            ));
        }
        let read = move || protected::read(&self.text, &self.category, &self.keep);
        let (terms, preview) = tokio::task::spawn_blocking(read)
            .await
            .map_err(ApiError::internal)?;
        if preview.terms > MAX_TERMS {
            return Err(ApiError::bad_request(
                "too_many_terms",
                format!("A list holds at most {MAX_TERMS} terms."),
            ));
        }
        Ok((name, terms, preview))
    }

    /// The same, for a list that is stored.
    async fn complete(self) -> ApiResult<(String, ListTerms, Preview)> {
        let read = self.read().await?;
        if read.0.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_name",
                "A list needs a name.",
            ));
        }
        if read.2.terms == 0 {
            return Err(ApiError::bad_request(
                "no_terms",
                "There is no term to protect in this list.",
            ));
        }
        Ok(read)
    }
}

/// Says what a list would do. Nothing is stored.
async fn preview(Body(import): Body<Import>) -> ApiResult<Json<Preview>> {
    Ok(Json(import.read().await?.2))
}

async fn add(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(import): Body<Import>,
) -> ApiResult<Json<Value>> {
    if state.run(Store::term_lists).await?.len() >= MAX_LISTS {
        return Err(ApiError::conflict(
            "too_many_lists",
            "There are too many lists: replace or delete one.",
        ));
    }
    let (name, terms, preview) = import.complete().await?;
    let target = Some(format!("{} terms", preview.terms));
    let id = audited(&state, &user, "terms.list.create", target, {
        move |store, by| store.add_term_list(by, &name, &terms)
    })
    .await?;
    Ok(Json(json!({ "id": id, "terms": preview.terms })))
}

/// The whole list is replaced, and no other one.
async fn replace(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(import): Body<Import>,
) -> ApiResult<Json<Value>> {
    let (name, terms, preview) = import.complete().await?;
    let target = Some(format!("{id}, {} terms", preview.terms));
    let known = audited(&state, &user, "terms.list.replace", target, {
        move |store, by| store.replace_term_list(by, id, &name, &terms)
    })
    .await?;
    if !known {
        return Err(ApiError::not_found());
    }
    Ok(Json(json!({ "id": id, "terms": preview.terms })))
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let target = Some(id.to_string());
    let known = audited(&state, &user, "terms.list.delete", target, {
        move |store, _| store.delete_term_list(id)
    })
    .await?;
    if !known {
        return Err(ApiError::not_found());
    }
    done()
}

async fn choose_directory(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(choice): Body<Choice>,
) -> Done {
    state.choose_directory_terms(choice).await?;
    let target = match choice {
        Choice {
            people: false,
            groups: false,
        } => "off",
        Choice {
            people: true,
            groups: false,
        } => "people",
        Choice {
            people: false,
            groups: true,
        } => "groups",
        Choice {
            people: true,
            groups: true,
        } => "people and groups",
    };
    let target = Some(target.to_owned());
    audited(&state, &user, "terms.directory", target, |_, _| Ok(())).await?;
    done()
}
