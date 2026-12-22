use std::time::Duration;

use serde_json::Value;

const MAX_REASON_CHARS: usize = 64;
/// A reason that shares this many consecutive bytes with a credential is
/// dropped.
const LEAK_WINDOW: usize = 6;

/// What went wrong with a provider. Never contains a credential or a part of
/// the conversation: providers quote both in their messages, so no message of
/// theirs is kept, only identifiers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("the provider rejected these credentials")]
    InvalidCredentials,
    #[error("these credentials do not give access to this model or operation")]
    PermissionDenied,
    #[error("the provider account has no credit or active billing")]
    NoCredit,
    #[error("the provider does not offer this model to this account")]
    ModelNotFound,
    #[error("the conversation is too long for this model")]
    TooLong,
    #[error("the provider's rate limit is reached")]
    RateLimited { retry_after: Option<Duration> },
    #[error("the provider is overloaded or unavailable")]
    Unavailable,
    #[error("the provider took too long to answer")]
    Timeout,
    /// Found when the program starts, not when a provider is called.
    #[error(
        "no certificate authority was found on this machine, so no HTTPS server can be trusted. \
         Install the package ca-certificates, or set SSL_CERT_FILE to a PEM file of authorities"
    )]
    NoAuthorities,
    #[error("the provider cannot be reached")]
    Unreachable,
    #[error("the connection was cut before the end of the reply")]
    Interrupted,
    /// `reason` is the provider's identifier for the problem and the name of
    /// the field at fault, for example `invalid_value temperature`.
    #[error("the provider refused the request (HTTP {status}){}", suffix(.reason))]
    Rejected { status: u16, reason: Option<String> },
    #[error("unexpected reply from the provider: {0}")]
    Protocol(&'static str),
    #[error("{0}")]
    InvalidRequest(&'static str),
    #[error("{0}")]
    InvalidAccount(&'static str),
    #[error("this address is not allowed for an AI provider")]
    ForbiddenAddress,
}

fn suffix(reason: &Option<String>) -> String {
    reason
        .as_ref()
        .map(|r| format!(": {r}"))
        .unwrap_or_default()
}

impl ProviderError {
    /// Stable identifier, for translation by the front end.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidCredentials => "invalid_credentials",
            Self::PermissionDenied => "permission_denied",
            Self::NoCredit => "no_credit",
            Self::ModelNotFound => "model_not_found",
            Self::TooLong => "conversation_too_long",
            Self::RateLimited { .. } => "rate_limited",
            Self::Unavailable => "unavailable",
            Self::Timeout => "timeout",
            Self::Unreachable => "unreachable",
            Self::Interrupted => "interrupted",
            Self::Rejected { .. } => "rejected",
            Self::NoAuthorities => "no_authorities",
            Self::Protocol(_) => "protocol",
            Self::InvalidRequest(_) => "invalid_request",
            Self::InvalidAccount(_) => "invalid_account",
            Self::ForbiddenAddress => "forbidden_address",
        }
    }

    /// Interprets an error reply. `code_hint` is the error type some providers
    /// send in a header.
    pub(crate) fn from_reply(
        status: u16,
        code_hint: Option<&str>,
        retry_after: Option<Duration>,
        body: &[u8],
        secrets: &[&str],
    ) -> Self {
        let body: Value = serde_json::from_slice(body).unwrap_or_default();
        let (codes, message) = describe(&body);
        let coded = |names: &[&str]| {
            names
                .iter()
                .any(|name| codes.iter().any(|c| c == name) || code_hint == Some(*name))
        };
        let lower = message.to_lowercase();

        if status == 401
            || coded(&[
                "authentication_error",
                "invalid_api_key",
                "API_KEY_INVALID",
                "UnrecognizedClientException",
                "InvalidSignatureException",
                "InvalidClientTokenId",
                "SignatureDoesNotMatch",
                "IncompleteSignatureException",
                "MissingAuthenticationTokenException",
                "ExpiredTokenException",
            ])
        {
            return Self::InvalidCredentials;
        }
        if status == 402 || coded(&["insufficient_quota", "billing_error"]) {
            return Self::NoCredit;
        }
        if status == 413
            || coded(&["context_length_exceeded", "request_too_large"])
            || lower.contains("prompt is too long")
            || lower.contains("input is too long")
            || lower.contains("maximum context length")
        {
            return Self::TooLong;
        }
        if status == 403 || coded(&["permission_error", "AccessDeniedException"]) {
            return Self::PermissionDenied;
        }
        if status == 429 || coded(&["rate_limit_error", "throttlingException"]) {
            return Self::RateLimited { retry_after };
        }
        if status == 404 || coded(&["not_found_error", "model_not_found"]) {
            return Self::ModelNotFound;
        }
        if matches!(status, 408 | 504) || coded(&["timeout_error", "modelTimeoutException"]) {
            return Self::Timeout;
        }
        if status >= 500
            || coded(&[
                "api_error",
                "overloaded_error",
                "server_error",
                "internalServerException",
                "modelStreamErrorException",
                "serviceUnavailableException",
            ])
        {
            return Self::Unavailable;
        }
        Self::Rejected {
            status,
            reason: reason(&body, &codes, secrets),
        }
    }
}

/// Error identifiers and message, whatever the provider's layout.
fn describe(body: &Value) -> (Vec<String>, String) {
    // Gemini sometimes wraps the error in an array.
    let body = body.get(0).unwrap_or(body);
    let error = body.get("error").filter(|e| e.is_object()).unwrap_or(body);
    let mut codes: Vec<String> = ["type", "code", "status", "__type"]
        .iter()
        .filter_map(|key| error.get(*key)?.as_str().map(str::to_owned))
        .collect();
    if let Some(details) = error.get("details").and_then(Value::as_array) {
        codes.extend(
            details
                .iter()
                .filter_map(|d| d.get("reason")?.as_str().map(str::to_owned)),
        );
    }
    let message = [
        error.get("message"),
        error.get("Message"),
        body.get("error"),
    ]
    .into_iter()
    .flatten()
    .find_map(Value::as_str)
    .unwrap_or_default();
    (codes, message.to_owned())
}

/// The most precise identifier of the problem and the field at fault.
fn reason(body: &Value, codes: &[String], secrets: &[&str]) -> Option<String> {
    let field = body.pointer("/error/param").and_then(Value::as_str);
    let code = body.pointer("/error/code").and_then(Value::as_str);
    let code = code.or(codes.first().map(String::as_str));
    let kept: Vec<&str> = [code, field]
        .into_iter()
        .flatten()
        .filter(|word| is_identifier(word) && !leaks(word, secrets))
        .collect();
    (!kept.is_empty()).then(|| kept.join(" "))
}

/// Letters, dots and underscores only: no key, number or sentence passes.
fn is_identifier(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= MAX_REASON_CHARS
        && word
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'.'))
}

fn leaks(word: &str, secrets: &[&str]) -> bool {
    secrets.iter().any(|secret| {
        secret
            .as_bytes()
            .windows(LEAK_WINDOW)
            .any(|part| word.as_bytes().windows(LEAK_WINDOW).any(|w| w == part))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(status: u16, body: &str) -> ProviderError {
        ProviderError::from_reply(status, None, None, body.as_bytes(), &["key-abcdef-123456"])
    }

    #[test]
    fn layouts_of_every_provider_are_understood() {
        use ProviderError::*;
        let cases = [
            (401, "{}", InvalidCredentials),
            (
                400,
                r#"{"error":{"code":400,"message":"API key not valid.","status":"INVALID_ARGUMENT",
                   "details":[{"reason":"API_KEY_INVALID"}]}}"#,
                InvalidCredentials,
            ),
            (403, r#"{"message":"not authorized"}"#, PermissionDenied),
            (
                403,
                r#"{"__type":"UnrecognizedClientException","message":"x"}"#,
                InvalidCredentials,
            ),
            (
                429,
                r#"{"error":{"type":"insufficient_quota","code":"insufficient_quota"}}"#,
                NoCredit,
            ),
            (
                429,
                r#"{"error":{"type":"rate_limit_error"}}"#,
                RateLimited { retry_after: None },
            ),
            (
                400,
                r#"{"error":{"code":"context_length_exceeded","message":"x"}}"#,
                TooLong,
            ),
            (
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 1 > 0"}}"#,
                TooLong,
            ),
            (404, "not json at all", ModelNotFound),
            (529, r#"{"error":{"type":"overloaded_error"}}"#, Unavailable),
            (504, "", Timeout),
            (200, r#"{"error":{"type":"overloaded_error"}}"#, Unavailable),
        ];
        for (status, body, expected) in cases {
            assert_eq!(reply(status, body), expected, "{status} {body}");
        }
    }

    #[test]
    fn messages_of_the_provider_are_never_repeated() {
        let quotes = [
            r#"{"error":{"message":"Bad value key-abcdef-123456"}}"#,
            r#"{"error":{"message":"Cannot read: my name is Jeanne Exemple"}}"#,
            r#"{"error":"my name is Jeanne Exemple"}"#,
            r#"{"error":{"code":"my name is Jeanne","param":"key-abcdef-123456"}}"#,
            r#"{"error":{"code":"abcdef","param":"abcdef"}}"#,
        ];
        for body in quotes {
            let expected = ProviderError::Rejected {
                status: 400,
                reason: None,
            };
            let error = ProviderError::from_reply(
                400,
                None,
                None,
                body.as_bytes(),
                &["key-abcdef-123456", "abcdef"],
            );
            assert_eq!(error, expected, "{body}");
        }
    }

    #[test]
    fn identifiers_of_the_problem_are_kept() {
        let body = r#"{"error":{"type":"invalid_request_error","code":"invalid_value",
            "param":"temperature","message":"x"}}"#;
        assert_eq!(
            reply(400, body).to_string(),
            "the provider refused the request (HTTP 400): invalid_value temperature"
        );
        let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"x"}}"#;
        assert_eq!(
            reply(400, body).to_string(),
            "the provider refused the request (HTTP 400): invalid_request_error"
        );
    }
}
