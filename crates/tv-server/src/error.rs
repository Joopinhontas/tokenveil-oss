//! Error answers: `{"detail": "...", "code": "..."}`. `detail` is written for
//! people, `code` never changes.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use tv_core::{Busy, EngineError, SessionError};

use crate::crypto::CryptoError;
use crate::store::DbError;

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Debug, Clone)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    detail: Value,
    retry_after: Option<u64>,
    /// One more field, for what a program needs to know.
    more: Option<(&'static str, Value)>,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, detail: impl Into<Value>) -> Self {
        Self {
            status,
            code,
            detail: detail.into(),
            retry_after: None,
            more: None,
        }
    }

    /// Names the part of a project that could not be sent, by its identifier:
    /// its name is user text and has no place in an error.
    pub fn about(mut self, item: impl Into<Value>) -> Self {
        self.more = Some(("item", item.into()));
        self
    }

    /// Names the line of the memory that could not be sent.
    pub fn about_line(mut self, line: i64) -> Self {
        self.more = Some(("memory_line", line.into()));
        self
    }

    /// Names the place of a file that stops it, from a closed list.
    pub fn at(mut self, place: impl Into<Value>) -> Self {
        self.more = Some(("place", place.into()));
        self
    }

    /// Says how many `what` the error is about.
    pub fn counting(mut self, what: &'static str, count: i64) -> Self {
        self.more = Some((what, count.into()));
        self
    }

    /// Stable identifier of the problem.
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// Text for people, or the list of problems of an invalid body.
    pub fn detail(&self) -> &Value {
        &self.detail
    }

    pub fn bad_request(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, detail.into())
    }

    /// Body that does not have the expected shape.
    pub fn invalid_body(reason: impl Into<String>) -> Self {
        let detail = json!([{ "type": "invalid", "loc": ["body"], "msg": reason.into() }]);
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_body", detail)
    }

    pub fn too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "This request is too large.",
        )
    }

    pub fn unauthorized() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", "Unauthorized")
    }

    pub fn wrong_credentials() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "wrong_credentials",
            "Wrong user name or password.",
        )
    }

    pub fn forbidden(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, detail.into())
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Not Found")
    }

    pub fn method_not_allowed() -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "Method Not Allowed",
        )
    }

    pub fn conflict(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, detail.into())
    }

    pub fn gone(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::GONE, "gone", detail.into())
    }

    /// Problem with the API key of a program.
    pub fn api_key(code: &'static str, detail: &'static str) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, detail)
    }

    pub fn too_many_requests(retry_after: u64) -> Self {
        Self {
            retry_after: Some(retry_after),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "Too many attempts. Try again later.",
            )
        }
    }

    pub fn too_many_streams() -> Self {
        Self {
            retry_after: Some(30),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_streams",
                "Too many conversations are open at the same time. Close some tabs.",
            )
        }
    }

    /// The limit of the AI provider, not ours.
    pub fn rate_limited(detail: String, retry_after: u64) -> Self {
        Self {
            retry_after: Some(retry_after),
            ..Self::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", detail)
        }
    }

    /// An AI provider failed.
    pub fn bad_gateway(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, code, detail.into())
    }

    pub fn unavailable(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, code, detail.into())
    }

    /// The cause goes to the log, which never holds a stored value, and not to
    /// the client.
    pub fn internal(cause: impl std::fmt::Display) -> Self {
        tracing::error!(%cause, "request failed");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Internal error. The server log has the details.",
        )
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.detail.as_str().unwrap_or(self.code))
    }
}

impl From<DbError> for ApiError {
    fn from(error: DbError) -> Self {
        match error {
            DbError::Session(error) => error.into(),
            DbError::ProjectChanged => Self::conflict(
                "project_changed",
                "The project changed while this message was being prepared. Send it again.",
            ),
            DbError::MemoryChanged => Self::conflict(
                "memory_changed",
                "Your memory changed while this message was being prepared. Send it again.",
            ),
            other => Self::internal(other),
        }
    }
}

/// Nothing was sent: the text could not be masked.
impl From<SessionError> for ApiError {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::Engine(error) => error.into(),
            SessionError::Full => Self::conflict(
                "conversation_full",
                "This conversation holds too many sensitive values. Start a new one.",
            ),
            other => Self::internal(other),
        }
    }
}

impl From<EngineError> for ApiError {
    fn from(error: EngineError) -> Self {
        tracing::error!(%error, "a text could not be analysed, it was blocked");
        Self::unavailable(
            "detection_failed",
            "Sensitive data could not be searched for. Nothing was sent.",
        )
    }
}

/// Too many large analyses at the same time: nothing was analysed or sent.
impl From<Busy> for ApiError {
    fn from(busy: Busy) -> Self {
        Self {
            retry_after: Some(busy.retry_after.as_secs().max(1)),
            ..Self::unavailable(
                "server_busy",
                "The server is busy with other large texts. Nothing was sent. Try again in a moment.",
            )
        }
    }
}

impl From<CryptoError> for ApiError {
    fn from(error: CryptoError) -> Self {
        Self::internal(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = json!({ "detail": self.detail, "code": self.code });
        if let Some((field, value)) = self.more {
            body[field] = value;
        }
        let mut response = (self.status, Json(body)).into_response();
        if let Some(seconds) = self.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}
