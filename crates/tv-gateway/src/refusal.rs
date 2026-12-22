//! Errors written by the gateway, in the shape each client can display.

use std::time::Duration;

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::mask::MaskError;
use crate::provider::Provider;

/// Why a request was not answered by the provider. Messages never contain a
/// value found in the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub status: StatusCode,
    /// Stable identifier, kept in the activity log and translated by the
    /// administration page.
    pub code: &'static str,
    /// What the person reads in the client.
    pub reason: String,
    /// Seconds after which the same request may succeed.
    pub retry_after: Option<u64>,
}

impl Refusal {
    pub fn new(status: StatusCode, code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            status,
            code,
            reason: reason.into(),
            retry_after: None,
        }
    }

    /// Too many large analyses at the same time: nothing was analysed or
    /// sent, and the clients try again by themselves.
    pub fn busy(retry_after: Duration) -> Self {
        Self {
            retry_after: Some(retry_after.as_secs().max(1)),
            ..Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "server_busy",
                "request not sent, the server is busy with other large analyses. Nothing was \
                 sent. Try again in a moment",
            )
        }
    }

    /// Codex retries other statuses for seconds without a word, and both
    /// clients take 401 and 403 as a problem with their own login. They show
    /// this one at once.
    pub fn blocked(code: &'static str, reason: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, reason)
    }

    /// The network failed: trying again is the right thing to do.
    pub fn upstream(code: &'static str, reason: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, code, reason)
    }

    pub fn into_response(self, provider: Option<Provider>) -> Response {
        let message = format!("TokenVeil: {}", self.reason);
        let (kind, retry) = match self.status {
            StatusCode::NOT_FOUND => ("not_found_error", "false"),
            StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE => ("api_error", "true"),
            _ => ("invalid_request_error", "false"),
        };
        let body = match provider {
            Some(Provider::Anthropic) => {
                json!({"type": "error", "error": {"type": kind, "message": message}})
            }
            _ => json!({"error": {
                "message": message, "type": kind, "param": null, "code": "tokenveil_refused",
            }}),
        };
        let mut response = (self.status, Json(body)).into_response();
        response
            .headers_mut()
            .insert("x-should-retry", HeaderValue::from_static(retry));
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if let Some(seconds) = self.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

impl From<MaskError> for Refusal {
    fn from(error: MaskError) -> Self {
        let code = match error {
            MaskError::Busy(busy) => return Self::busy(busy.retry_after),
            MaskError::UnknownBlob => "unknown_block",
            MaskError::Fixed { .. } => "cannot_mask_there",
            MaskError::Engine(_) => "detection_failed",
            MaskError::Store(_) => "storage_failed",
        };
        Self::blocked(code, format!("request blocked, {error}. Nothing was sent"))
    }
}
