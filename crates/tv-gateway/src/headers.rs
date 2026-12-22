//! Which headers cross the gateway.

use axum::http::{header, HeaderMap, HeaderName, HeaderValue};

use tv_core::Secret;

use crate::access::quotes;
use crate::outbound::Fixed;
use crate::provider::Provider;
use crate::refusal::Refusal;
use crate::shape;

/// Carries the TokenVeil key when the client also sends its own credential.
pub const KEY_HEADER: &str = "x-tokenveil-key";

/// Credentials the clients can send to their provider.
pub const CREDENTIALS: [&str; 5] = [
    "authorization",
    "x-api-key",
    "chatgpt-account-id",
    "openai-organization",
    "openai-project",
];

/// Headers of the request that the provider needs, credentials excluded, and
/// their values to check.
pub fn to_provider(
    provider: Provider,
    from: &HeaderMap,
) -> Result<(HeaderMap, Vec<Fixed>), Refusal> {
    let mut to = HeaderMap::new();
    let mut fixed = Vec::new();
    for (name, value) in from {
        if !is_forwarded(provider, name.as_str()) {
            continue;
        }
        let Some(text) = value.to_str().ok().filter(|v| shape::is_header_value(v)) else {
            return Err(Refusal::blocked(
                "content_not_checked",
                format!("request blocked, the header {name} has an unexpected value"),
            ));
        };
        // Features of the provider have new names at any time. Analysed, one
        // unknown word would stop every request of the client.
        let rest = if matches!(name.as_str(), "anthropic-beta" | "openai-beta") {
            let unknown = |item: &&str| !shape::is_dated_feature(item);
            let items = text.split(',').map(str::trim).filter(unknown);
            items.collect::<Vec<_>>().join(", ")
        } else {
            text.to_owned()
        };
        if !rest.is_empty() && !shape::is_id(&rest) {
            fixed.push(Fixed {
                label: None,
                text: rest,
                place: "a header of the request",
            });
        }
        to.append(name.clone(), value.clone());
    }
    to.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    // The reply must be readable to restore it.
    to.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );
    Ok((to, fixed))
}

fn is_forwarded(provider: Provider, name: &str) -> bool {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));
    if CREDENTIALS.contains(&name) {
        return false;
    }
    if matches!(
        name,
        "accept" | "user-agent" | "x-client-request-id" | "idempotency-key"
    ) || name.starts_with("x-stainless-")
    {
        return true;
    }
    match provider {
        Provider::Anthropic => name == "x-app" || starts(&["anthropic-", "x-claude-code-"]),
        Provider::OpenAi | Provider::ChatGpt => {
            // Holds workspace paths and repository addresses. The body has a
            // copy, which is analysed.
            name != "x-codex-turn-metadata"
                && (matches!(
                    name,
                    "originator"
                        | "version"
                        | "session-id"
                        | "session_id"
                        | "thread-id"
                        | "thread_id"
                ) || starts(&["openai-", "x-openai-", "x-codex-", "x-oai-"]))
        }
    }
}

/// Headers of the reply, without those that only concern the connection to the
/// provider or that would act on the address of the gateway. When the server
/// `added` credentials, those that describe its account are dropped too.
pub fn to_client(from: &HeaderMap, added: &[Secret]) -> HeaderMap {
    const DROPPED: [HeaderName; 13] = [
        header::CONNECTION,
        header::TRANSFER_ENCODING,
        header::CONTENT_LENGTH,
        header::CONTENT_ENCODING,
        header::TRAILER,
        header::UPGRADE,
        header::SET_COOKIE,
        header::ALT_SVC,
        header::LOCATION,
        header::STRICT_TRANSPORT_SECURITY,
        header::PROXY_AUTHENTICATE,
        header::CONTENT_SECURITY_POLICY,
        header::LINK,
    ];
    let private = |name: &HeaderName, value: &HeaderValue| {
        !added.is_empty()
            && (name.as_str().contains("organization")
                || name.as_str().contains("project")
                || quotes(value.as_bytes(), added))
    };
    from.iter()
        .filter(|(name, value)| !private(name, value))
        .filter(|(name, _)| {
            !DROPPED.contains(name)
                && !name.as_str().starts_with("access-control-")
                && !matches!(name.as_str(), "keep-alive" | "report-to" | "nel")
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// Query parameters are few and known. Anything else could carry data.
pub fn check_query(query: Option<&str>) -> Result<(), Refusal> {
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let version = |v: &str| {
            v.len() <= 32
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        let valid = match name {
            "beta" => matches!(value, "true" | "false"),
            "limit" => value.len() <= 4 && value.bytes().all(|b| b.is_ascii_digit()),
            "client_version" => version(value),
            "after_id" | "before_id" => shape::is_model(value),
            _ => false,
        };
        if !valid {
            return Err(Refusal::blocked(
                "content_not_checked",
                "request blocked, its address has an unknown query parameter",
            ));
        }
    }
    Ok(())
}
