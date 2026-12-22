//! Reads the files of the users, always in a process of its own.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::multipart::{MultipartError, MultipartRejection};
use axum::extract::Multipart;
use axum::http::StatusCode;
use tv_core::{EngineError, Session};
use tv_docs::{
    extract, restore, DocError, Draft, ExtractOptions, Limits, MaskedCopy, Note, Plan, Redaction,
    RestoredCopy,
};

use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use crate::turns::Place;
use crate::veil::rules;

/// The limit of the reader, and the form around the file.
pub(crate) const MAX_UPLOAD: usize = 21 * 1024 * 1024;
/// Text that a file may hold when all of it is analysed at once.
pub(crate) const MAX_ANALYSED: usize = 2 * 1024 * 1024;

/// A form with a file, and the fields that come before it.
pub(crate) struct Received {
    pub fields: HashMap<String, String>,
    pub name: String,
    pub bytes: Vec<u8>,
}

pub(crate) async fn receive(form: Result<Multipart, MultipartRejection>) -> ApiResult<Received> {
    let mut form = form.map_err(|error| ApiError::invalid_body(error.body_text()))?;
    let unreadable = |error: MultipartError| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::too_large()
        } else {
            ApiError::invalid_body("The form cannot be read.")
        }
    };
    let mut fields = HashMap::new();
    loop {
        let field = form.next_field().await.map_err(unreadable)?;
        let field =
            field.ok_or_else(|| ApiError::invalid_body("The field \"file\" is missing."))?;
        let key = field.name().unwrap_or_default().to_owned();
        if key != "file" {
            fields.insert(key, field.text().await.map_err(unreadable)?);
            continue;
        }
        // Some browsers send a path.
        let name = field.file_name().unwrap_or_default();
        let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
        return Ok(Received {
            fields,
            name: name.to_owned(),
            bytes: field.bytes().await.map_err(unreadable)?.into(),
        });
    }
}

/// What a file gave.
pub struct FileText {
    pub text: String,
    /// What the user should know about it.
    pub notes: Vec<Note>,
}

impl ServerState {
    /// Text of a file. Only the extension of `name` is used. `place` is the
    /// one of the user in [`Self::reading`].
    pub(crate) async fn read_file(
        &self,
        name: String,
        bytes: Vec<u8>,
        place: Place,
    ) -> ApiResult<FileText> {
        let options = self.reader_options(Limits::default())?;
        let turn = self.reading().turn(&place).await;
        tokio::task::spawn_blocking(move || {
            // Given back when the reader is gone, not when the user is: who
            // hangs up and tries again must not start one more each time.
            let _held = (turn, place);
            let document = extract(&name, &bytes, &options)?;
            Ok(FileText {
                text: document.text(),
                notes: document.notes,
            })
        })
        .await
        .map_err(ApiError::internal)?
        .map_err(refused)
    }

    fn reader_options(&self, limits: Limits) -> ApiResult<ExtractOptions> {
        let worker = self.reader().cloned().ok_or_else(|| {
            ApiError::unavailable("files_unavailable", "This server does not read files.")
        })?;
        Ok(ExtractOptions {
            worker: Some(worker),
            limits,
            ..ExtractOptions::default()
        })
    }

    /// Finds what a user must mask in a file. Only the extension of `name` is
    /// used.
    pub(crate) async fn analyse_file(
        &self,
        username: &str,
        name: String,
        bytes: Vec<u8>,
        place: &Place,
    ) -> ApiResult<Redaction> {
        let options = self.reader_options(Limits {
            text_bytes: MAX_ANALYSED,
            ..Limits::default()
        })?;
        let turn = self.reading().turn(place).await;
        let draft = blocking(move || {
            let _held = turn;
            Draft::read(&name, bytes, options)
        })
        .await?;
        let reader = username.to_owned();
        let rules = self.run(move |store| rules(store, &reader)).await?;
        let mine = self.analysing().place(username).await;
        let (admission, bytes) = (Arc::clone(self.admission()), draft.text_bytes());
        let pass = tokio::task::spawn_blocking(move || admission.admit(bytes))
            .await
            .map_err(ApiError::internal)??;
        let turn = self.analysing().turn(&mine).await;
        let engine = self.shared_engine();
        blocking(move || {
            let _held = (mine, pass, turn);
            draft.detect(engine.as_ref(), &rules.options)
        })
        .await
    }

    pub(crate) async fn write_masked(
        &self,
        redaction: Redaction,
        plan: Plan,
        place: &Place,
    ) -> ApiResult<MaskedCopy> {
        let turn = self.reading().turn(place).await;
        blocking(move || {
            let _held = turn;
            redaction.finish(&plan)
        })
        .await
    }

    /// Puts the values of `session` back in a file.
    pub(crate) async fn write_restored(
        &self,
        name: String,
        bytes: Vec<u8>,
        session: Session,
        place: &Place,
    ) -> ApiResult<RestoredCopy> {
        let options = self.reader_options(Limits::default())?;
        let turn = self.reading().turn(place).await;
        blocking(move || {
            let _held = turn;
            restore(&name, &bytes, &options, &session)
        })
        .await
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DocError> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(ApiError::internal)?
        .map_err(refused)
}

/// The errors of the reader have no room for a part of the file.
pub(crate) fn refused(error: DocError) -> ApiError {
    let code = match &error {
        DocError::TooLarge { .. } => return ApiError::too_large(),
        DocError::Unsupported => "file_unsupported",
        DocError::Limit(_) => "file_limit",
        DocError::Protected => "file_protected",
        DocError::Macros => "file_macros",
        DocError::Empty => "file_empty",
        DocError::OcrMissing { .. } | DocError::OcrFailed { .. } => "file_scanned",
        DocError::Damaged(_) => "file_damaged",
        DocError::NotIsolated => {
            tracing::error!("{}", crate::health::NOT_ISOLATED);
            return ApiError::unavailable(
                "files_not_isolated",
                "This server cannot read files safely, so it refuses them. An administrator \
                 finds what to do in the state of the installation.",
            );
        }
        DocError::Worker(fault) => return failed(fault),
        DocError::ReadOnly => "file_read_only",
        DocError::Detection => {
            return EngineError::Detection("in the texts of a file".into()).into()
        }
        DocError::Leftover(place) => {
            let place = serde_json::to_value(place).unwrap_or_default();
            return ApiError::bad_request("copy_incomplete", error.to_string()).at(place);
        }
    };
    ApiError::bad_request(code, error.to_string())
}

fn failed(cause: &dyn std::fmt::Display) -> ApiError {
    tracing::error!(%cause, "a file was not read");
    ApiError::unavailable("reader_failed", "The file could not be read safely.")
}
