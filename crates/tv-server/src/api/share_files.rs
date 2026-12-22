//! Files masked for an AI that is used elsewhere, and put back when it returns
//! them. They go through the memory of the server and are never kept.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::Method;
use axum::Json;
use base64::prelude::{Engine as _, BASE64_STANDARD};
use serde_json::{json, Value};
use tv_core::{Escape, RestorePolicy, Session};
use tv_docs::{Format, MaskedCopy, Note};

use super::shares::{add_text, clean_title, expiry, one_day, open, unlock, usable, Readers};
use crate::error::{ApiError, ApiResult};
use crate::files::{receive, refused, Received, MAX_ANALYSED, MAX_UPLOAD};
use crate::routes::{route, Access, CurrentUser, Route};
use crate::state::ServerState;
use crate::store::{CopiedFile, NewShare, User};
use crate::turns::Place;
use crate::veil::Said;

const MAX_NAME_CHARS: usize = 200;
/// What is kept of a copy, to recognise it in a list.
const KEPT_PREVIEW: usize = 1_000;
/// What a page shows of it.
const SHOWN_PREVIEW: usize = 50_000;

pub fn routes() -> Vec<Route> {
    use Access::User;
    let mask_one = "/api/mapping-share/file";
    let restore_one = "/api/mapping-share/restore-file";
    vec![
        route(Method::POST, mask_one, User, mask).up_to(MAX_UPLOAD),
        route(Method::POST, restore_one, User, restore).up_to(MAX_UPLOAD),
    ]
}

/// What the form says about the mapping.
struct Wanted {
    /// Goes on with this one.
    code: Option<String>,
    title: Option<String>,
    expires_at: Option<f64>,
    export_allowed: bool,
}

impl Wanted {
    fn of(form: &mut Received) -> ApiResult<Self> {
        let mut take = |name: &str| form.fields.remove(name).filter(|text| !text.is_empty());
        let hours = match take("expires_in_hours").as_deref() {
            None => one_day(),
            Some("none") => None,
            Some(hours) => Some(hours.parse().map_err(|_| {
                ApiError::invalid_body("expires_in_hours must be a number or \"none\"")
            })?),
        };
        Ok(Self {
            code: take("share_code"),
            title: clean_title(take("title")),
            expires_at: expiry(hours),
            export_allowed: take("export_allowed").as_deref() == Some("true"),
        })
    }
}

fn cut(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(end, _)| &text[..end])
}

async fn mask(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    form: Result<Multipart, MultipartRejection>,
) -> ApiResult<Json<Value>> {
    // Before the file is received: one in memory for each user.
    let place = state.reading().place(&user.username).await;
    let mut form = receive(form).await?;
    let wanted = Wanted::of(&mut form)?;
    if let Some(code) = &wanted.code {
        usable(&state, &user, code).await?;
    }
    if Format::of(&form.name).map_err(refused)?.can_be_rewritten() {
        mask_copy(&state, &user, form, wanted, place).await
    } else {
        mask_text(&state, &user, form, wanted, place).await
    }
}

/// A PDF or a picture cannot be written again: its text can.
async fn mask_text(
    state: &ServerState,
    user: &User,
    form: Received,
    wanted: Wanted,
    place: Place,
) -> ApiResult<Json<Value>> {
    let listed = CopiedFile {
        name: form.name.chars().take(MAX_NAME_CHARS).collect(),
        tokens: BTreeSet::new(),
    };
    let file = state.read_file(form.name, form.bytes, place).await?;
    if file.text.len() > MAX_ANALYSED {
        return Err(ApiError::too_large());
    }
    let said = Said::alone(file.text);
    let masked = match wanted.code {
        Some(code) => add_text(state, user, said, code).await?,
        None => {
            let (title, expires_at) = (wanted.title, wanted.expires_at);
            open(
                state,
                user,
                said,
                title,
                expires_at,
                Readers::Colleagues {
                    export_allowed: wanted.export_allowed,
                },
            )
            .await?
        }
    };
    let (username, code) = (user.username.clone(), masked.code.clone());
    state
        .run(move |store| store.add_copied_file(&username, &code, listed))
        .await?;
    Ok(Json(json!({
        "share_code": masked.code,
        "anonymized": masked.text,
        "cut": false,
        "detected": masked.detected,
        "file": null,
        "removed": [],
        "notes": file.notes,
    })))
}

async fn mask_copy(
    state: &ServerState,
    user: &User,
    form: Received,
    wanted: Wanted,
    place: Place,
) -> ApiResult<Json<Value>> {
    let name: String = form.name.chars().take(MAX_NAME_CHARS).collect();
    let username = user.username.clone();
    let redaction = state
        .analyse_file(&username, form.name, form.bytes, &place)
        .await?;
    let (redaction, plan, mut session) = match wanted.code.clone() {
        // Saved before the copy exists: no token leaves without its value.
        Some(code) => {
            let redaction = Arc::new(redaction);
            let (owner, held) = (username.clone(), Arc::clone(&redaction));
            let plan = state
                .run(move |store| {
                    store.extend_share(&owner, &code, |session| Ok(held.mask(session)?))
                })
                .await?
                .ok_or_else(ApiError::not_found)?;
            let redaction = Arc::into_inner(redaction)
                .ok_or_else(|| ApiError::internal("a file is still being masked"))?;
            (redaction, plan, None)
        }
        None => {
            let mut session = Session::new();
            let plan = redaction.mask(&mut session)?;
            (redaction, plan, Some(session))
        }
    };
    let copy = state.write_masked(redaction, plan, &place).await?;
    let file = CopiedFile {
        name,
        tokens: copy.tokens.clone(),
    };
    let (preview, counts) = (copy.text.clone(), copy.counts.clone());
    let code = state
        .run(move |store| {
            let code = match (session.take(), wanted.code) {
                (Some(session), _) => store.create_share(
                    &username,
                    &NewShare {
                        title: wanted.title.as_deref(),
                        session: &session,
                        preview: cut(&preview, KEPT_PREVIEW),
                        expires_at: wanted.expires_at,
                        export_allowed: wanted.export_allowed,
                        files: &[file],
                        owner_only: false,
                    },
                )?,
                (None, code) => {
                    let code = code.unwrap_or_default();
                    store.add_copied_file(&username, &code, file)?;
                    code
                }
            };
            store.audit_masking(&username, None, &counts)?;
            Ok(code)
        })
        .await?;
    Ok(Json(masked_answer(&code, &copy)))
}

fn masked_answer(code: &str, copy: &MaskedCopy) -> Value {
    let shown = cut(&copy.text, SHOWN_PREVIEW);
    json!({
        "share_code": code,
        "anonymized": shown,
        "cut": shown.len() < copy.text.len(),
        "detected": copy.counts,
        "file": BASE64_STANDARD.encode(&copy.bytes),
        "mime": copy.format.mime(),
        "removed": copy.removed,
        "notes": Vec::<Note>::new(),
    })
}

/// Any colleague who holds the code can do it, as for a text.
async fn restore(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    form: Result<Multipart, MultipartRejection>,
) -> ApiResult<Json<Value>> {
    let place = state.reading().place(&user.username).await;
    let mut form = receive(form).await?;
    let code = form.fields.remove("share_code").unwrap_or_default();
    let format = Format::of(&form.name).map_err(refused)?;
    let session = unlock(&state, &user, "share.use", code.clone())
        .await?
        .ok_or_else(ApiError::not_found)?;
    let files = state.run(move |store| store.copied_files(&code)).await?;

    let name = form.name.clone();
    let known = session.clone();
    let copy = state
        .write_restored(form.name, form.bytes, known, &place)
        .await?;
    // The one it comes from: nothing else says it, as people rename files and
    // chats rename and convert them too.
    let alike = |file: &CopiedFile| Format::of(&file.name) == Ok(format);
    let origin = files
        .into_iter()
        .filter(|file| !file.tokens.is_empty())
        .max_by_key(|file| {
            let shared = file.tokens.intersection(&copy.restored).count();
            (alike(file), shared)
        });
    let value = |token: &str| {
        let restored = session.restore(token, Escape::None, &RestorePolicy::everything());
        restored.text
    };
    let expected = origin.as_ref().map(|file| &file.tokens);
    let missing: Vec<Value> = expected
        .into_iter()
        .flat_map(|tokens| tokens.difference(&copy.restored))
        .map(|token| json!({ "token": token, "value": value(token) }))
        .collect();
    let unknown: BTreeSet<&String> = copy
        .left
        .iter()
        .filter(|token| value(token) == **token)
        .collect();
    Ok(Json(json!({
        "file": BASE64_STANDARD.encode(&copy.bytes),
        "mime": format.mime(),
        "name": origin.filter(alike).map_or(name, |file| file.name),
        "removed": copy.removed,
        "restored": copy.restored.len(),
        "missing": missing,
        "unknown": unknown,
    })))
}
