use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream;
use reqwest::Url;
use tv_core::{Activity, DetectOptions, EntityType, Escape, Outcome, Secret, StoreError};

use crate::access::{self, quotes, Caller};
use crate::headers;
use crate::inbound::{Place, Quoted, Restorer};
use crate::json::{self, Node};
use crate::mask::{Masker, Unsent};
use crate::outbound::Fixed;
use crate::provider::Provider;
use crate::refusal::Refusal;
use crate::sse::Splitter;
use crate::state::GatewayState;
use crate::stream::StreamRestorer;
use crate::usage::{Meter, Tokens, Usage};
use crate::{body, conversation, outbound, shape};

/// Largest reply read whole, and largest single event of a streamed one.
const MAX_REPLY_BYTES: usize = 64 << 20;

/// Serves `/anthropic`, `/openai`, `/chatgpt` and `GET /modes`. Refuses
/// everything else. Can be nested under a prefix.
pub fn router(state: GatewayState) -> Router {
    Router::new()
        .route("/modes", get(modes))
        .fallback(handle)
        .with_state(state)
}

/// Tells the setup tool of the clients which accounts a user may choose.
async fn modes(State(state): State<GatewayState>, headers: HeaderMap) -> Response {
    let answer = blocking(move || {
        let accounts = state.accounts.as_ref();
        let caller = match accounts {
            None => Caller::local(&headers),
            Some(accounts) => Caller::verified(accounts.keys.as_ref(), &headers)?,
        };
        access::modes(&caller.user, accounts, &state.config.upstreams)
    })
    .await
    .flatten();
    match answer {
        Ok(modes) => ([(header::CACHE_CONTROL, "no-store")], Json(modes)).into_response(),
        Err(refusal) => refusal.into_response(None),
    }
}

async fn handle(State(state): State<GatewayState>, request: Request) -> Response {
    let target = Provider::from_path(request.uri().path());
    let Some((provider, path)) = target.map(|(p, path)| (p, path.to_owned())) else {
        return Refusal::new(
            StatusCode::NOT_FOUND,
            "address_not_supported",
            "unknown address. Use /anthropic, /openai/v1 or /chatgpt as the base URL",
        )
        .into_response(None);
    };
    // Connection warm-up of Claude Code.
    if request.method() == Method::HEAD && matches!(path.as_str(), "" | "/" | "/api/hello") {
        return StatusCode::OK.into_response();
    }
    // Codex opens a WebSocket first and takes this status as a request to use
    // plain HTTP for the whole session.
    if request.headers().contains_key(header::UPGRADE) {
        return Refusal::new(
            StatusCode::UPGRADE_REQUIRED,
            "address_not_supported",
            "WebSocket is not supported, use HTTP",
        )
        .into_response(Some(provider));
    }

    let mut activity = Activity {
        unix_ms: unix_ms(),
        user: String::new(),
        client: client_name(request.headers()).to_owned(),
        provider: provider.name().to_owned(),
        model: String::new(),
        session_id: String::new(),
        counts: BTreeMap::new(),
        outcome: Outcome::Sent,
    };
    let ready = match prepare(&state, provider, path, request, &mut activity).await {
        Ok(ready) => ready,
        Err(refusal) => {
            activity.outcome = Outcome::Blocked {
                reason: refusal.code.to_owned(),
            };
            if record(&state, activity).await.is_err() {
                tracing::error!("a blocked request could not be recorded");
            }
            return refused(provider, refusal);
        }
    };
    if record(&state, activity).await.is_err() {
        let reason = "request blocked, the activity log is unavailable. Nothing was sent";
        return refused(provider, Refusal::blocked("activity_unavailable", reason));
    }
    match exchange(&state, provider, ready).await {
        Ok(response) => response,
        Err(refusal) => refused(provider, refusal),
    }
}

fn refused(provider: Provider, refusal: Refusal) -> Response {
    tracing::warn!(
        provider = provider.name(),
        status = refusal.status.as_u16(),
        reason = refusal.reason,
        "request refused"
    );
    refusal.into_response(Some(provider))
}

/// A request that can leave the machine.
struct Ready {
    method: Method,
    url: Url,
    headers: HeaderMap,
    body: Option<String>,
    /// Credentials added by the server.
    added: Vec<Secret>,
    reply: Option<Reply>,
}

async fn prepare(
    state: &GatewayState,
    provider: Provider,
    path: String,
    request: Request,
    activity: &mut Activity,
) -> Result<Ready, Refusal> {
    let (parts, body) = request.into_parts();
    let caller = match state.accounts.clone() {
        None => Caller::local(&parts.headers),
        Some(accounts) => {
            let headers = parts.headers.clone();
            blocking(move || Caller::verified(accounts.keys.as_ref(), &headers)).await??
        }
    };
    activity.user.clone_from(&caller.user);
    if !provider.serves(&parts.method, &path) {
        return Err(Refusal::blocked(
            "address_not_supported",
            "request blocked, this address is not supported because its content cannot be checked",
        ));
    }
    headers::check_query(parts.uri.query())?;
    let (mut headers, fixed) = headers::to_provider(provider, &parts.headers)?;
    let method = parts.method.clone();
    let raw = if method == Method::POST {
        let limit = state.config.max_body_bytes;
        let raw = axum::body::to_bytes(body, limit)
            .await
            .map_err(|_| body::too_large(limit))?;
        Some(raw)
    } else {
        None
    };

    let state = state.clone();
    let (ready, seen) = blocking(move || {
        let route = |model| {
            access::route(
                &caller,
                state.accounts.as_ref(),
                &state.config.upstreams,
                provider,
                (&path, parts.uri.query()),
                model,
            )
        };
        let (route, masked) = match raw {
            None => {
                let route = route(None)?;
                state.masker.check(&fixed, &options(&state)?)?;
                (route, None)
            }
            Some(raw) => {
                let source = body::decode(&parts.headers, &raw, state.config.max_body_bytes)?;
                let node = json::parse(&source).map_err(|error| {
                    Refusal::blocked("request_unreadable", format!("request blocked, {error}"))
                })?;
                // First, because a refusal here costs nothing.
                let route = route(node.str_of("model"))?;
                let mut masked = mask(
                    &state,
                    provider,
                    &caller.user,
                    &parts.headers,
                    &source,
                    &node,
                    fixed,
                )?;
                let usage = &mut masked.reply.meter.usage;
                usage.connection.clone_from(&route.connection);
                (route, Some(masked))
            }
        };
        let (body, reply, seen) = match masked {
            Some(masked) => (Some(masked.body), Some(masked.reply), Some(masked.seen)),
            None => (None, None, None),
        };
        let sent = body.as_deref().unwrap_or_default();
        let added = route.authenticate(method.as_str(), &mut headers, sent.as_bytes())?;
        Ok::<_, Refusal>((
            Ready {
                method,
                url: route.url,
                headers,
                body,
                added,
                reply,
            },
            seen,
        ))
    })
    .await??;
    if let Some(seen) = seen {
        activity.session_id = seen.session_id;
        activity.model = seen.model;
        activity.counts = seen.counts;
    }
    Ok(ready)
}

fn options(state: &GatewayState) -> Result<DetectOptions, Refusal> {
    (state.options)().map_err(|_| {
        Refusal::blocked(
            "settings_unreadable",
            "request blocked, the detection settings cannot be read",
        )
    })
}

struct Masked {
    body: String,
    reply: Reply,
    seen: Seen,
}

/// What the activity log says of a request.
struct Seen {
    session_id: String,
    model: String,
    counts: BTreeMap<EntityType, usize>,
}

fn mask(
    state: &GatewayState,
    provider: Provider,
    user: &str,
    headers: &HeaderMap,
    source: &str,
    node: &Node,
    headers_to_check: Vec<Fixed>,
) -> Result<Masked, Refusal> {
    if !matches!(node, Node::Object(_)) {
        return Err(Refusal::blocked(
            "request_unreadable",
            "request blocked, its body is not an object",
        ));
    }
    let plan = outbound::plan(node, state.config.allow_media).map_err(|error| {
        Refusal::blocked(
            "content_not_checked",
            format!(
            "request blocked, {error}. Nothing was sent. Remove it from the conversation, or ask \
             your administrator to allow such content"
        ),
        )
    })?;
    let session_id = conversation::session_id(user, provider, headers, node);
    let masked = state
        .masker
        .mask(&session_id, &plan, headers_to_check, &options(state)?)?;
    let model = node
        .str_of("model")
        .filter(|model| shape::is_model(model))
        .unwrap_or("unknown")
        .to_owned();
    Ok(Masked {
        body: plan.render(source, &masked.texts),
        reply: Reply {
            masker: Arc::clone(&state.masker),
            session_id: session_id.clone(),
            unsent: masked.unsent,
            restorer: Restorer::new(masked.session, state.config.restore_in_commands, node),
            meter: Meter {
                tokens: Tokens::default(),
                usage: Usage {
                    user: user.to_owned(),
                    provider: provider.family(),
                    model: model.clone(),
                    connection: None,
                    input_tokens: 0,
                    output_tokens: 0,
                },
                log: Arc::clone(&state.usage),
            },
        },
        seen: Seen {
            session_id,
            model,
            counts: masked.counts,
        },
    })
}

async fn exchange(
    state: &GatewayState,
    provider: Provider,
    mut ready: Ready,
) -> Result<Response, Refusal> {
    let mut upstream = state
        .client
        .request(ready.method, ready.url)
        .headers(ready.headers);
    if let Some(body) = ready.body {
        upstream = upstream.body(body);
    }
    let response = upstream.send().await.map_err(|error| {
        let name = provider.name();
        if error.is_timeout() {
            Refusal::upstream("timeout", format!("{name} did not answer in time"))
        } else {
            Refusal::upstream("unreachable", format!("{name} cannot be reached"))
        }
    })?;
    if let Some(reply) = &mut ready.reply {
        reply.masker.sent(std::mem::take(&mut reply.unsent));
    }
    // The client can do nothing about a credential it does not hold, and would
    // drop its own login. The message of the provider may quote the key.
    if !ready.added.is_empty() && response.status() == StatusCode::UNAUTHORIZED {
        return Err(Refusal::blocked(
            "invalid_credentials",
            format!(
            "{} refused the credential set up on the TokenVeil server. Contact your administrator",
            provider.name()
        ),
        ));
    }
    relay(response, ready.reply, ready.added).await
}

/// What is needed to restore the reply to a request.
struct Reply {
    masker: Arc<Masker>,
    unsent: Unsent,
    session_id: String,
    restorer: Restorer,
    meter: Meter,
}

impl Reply {
    fn remember(&self, written: Vec<(String, String)>) {
        for (restored, original) in written {
            let real = self.restorer.restore(&original, Place::Local, Escape::None);
            self.masker
                .remember(&self.session_id, &restored, &original, &real);
        }
    }
}

async fn relay(
    response: reqwest::Response,
    reply: Option<Reply>,
    added: Vec<Secret>,
) -> Result<Response, Refusal> {
    let status = response.status();
    if status.is_redirection() {
        // The client would follow it and send the original content there.
        return Err(Refusal::blocked(
            "protocol",
            "the provider answered with a redirect",
        ));
    }
    let encoded = response
        .headers()
        .get(header::CONTENT_ENCODING)
        .is_some_and(|encoding| encoding != "identity");
    if encoded {
        return Err(Refusal::blocked(
            "protocol",
            "the provider compressed its reply",
        ));
    }
    let headers = headers::to_client(response.headers(), &added);
    let streamed = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/event-stream"));
    let body = match reply {
        Some(reply) if streamed => restored_stream(response, reply, added),
        reply => {
            let raw = read(response).await?;
            if quotes(&raw, &added) {
                return Err(quoted());
            }
            Body::from(match reply {
                Some(mut reply) => restored_document(raw, &mut reply),
                None => raw,
            })
        }
    };
    let mut out = Response::new(body);
    *out.status_mut() = status;
    *out.headers_mut() = headers;
    Ok(out)
}

fn quoted() -> Refusal {
    Refusal::blocked(
        "reply_blocked",
        "the reply of the provider contained the credential of the server",
    )
}

async fn read(mut response: reqwest::Response) -> Result<Vec<u8>, Refusal> {
    let mut raw = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| {
        Refusal::upstream("interrupted", "the reply of the provider was interrupted")
    })? {
        if raw.len() + chunk.len() > MAX_REPLY_BYTES {
            return Err(Refusal::blocked(
                "protocol",
                "the reply of the provider is too large",
            ));
        }
        raw.extend_from_slice(&chunk);
    }
    Ok(raw)
}

fn restored_document(raw: Vec<u8>, reply: &mut Reply) -> Vec<u8> {
    let Ok(source) = std::str::from_utf8(&raw) else {
        return raw;
    };
    let Ok(node) = json::parse(source) else {
        return raw;
    };
    reply.meter.tokens.read(&node);
    let restored = reply
        .restorer
        .document(&node, reply.restorer.unknown_tool());
    let document = json::splice(source, &restored.edits);
    reply.remember(restored.written);
    document.into_bytes()
}

/// Streams the reply. Dropping the returned body, when the client leaves,
/// drops the response and closes the connection to the provider.
fn restored_stream(response: reqwest::Response, reply: Reply, added: Vec<Secret>) -> Body {
    struct Progress {
        response: reqwest::Response,
        splitter: Splitter,
        restorer: StreamRestorer,
        reply: Reply,
        added: Vec<Secret>,
        ended: bool,
    }
    let start = Progress {
        response,
        splitter: Splitter::default(),
        restorer: StreamRestorer::new(reply.restorer.clone(), added.clone()),
        reply,
        added,
        ended: false,
    };
    Body::from_stream(stream::try_unfold(start, |mut progress| async move {
        loop {
            if progress.ended {
                return Ok(None);
            }
            let mut out = Vec::new();
            let mut written = Vec::new();
            match progress.response.chunk().await? {
                Some(chunk) => {
                    progress.splitter.push(&chunk);
                    while let Some(event) = progress.splitter.next() {
                        let restored = progress.restorer.event(event, &mut written);
                        out.extend(restored.map_err(|Quoted| quoted().reason)?);
                    }
                    if progress.splitter.pending() > MAX_REPLY_BYTES {
                        return Err("an event of the provider is too large".into());
                    }
                }
                None => {
                    progress.ended = true;
                    if let Some(event) = progress.splitter.finish() {
                        let restored = progress.restorer.event(event, &mut written);
                        out.extend(restored.map_err(|Quoted| quoted().reason)?);
                    }
                    out.extend(progress.restorer.finish(&mut written));
                }
            }
            progress.reply.meter.tokens = progress.restorer.tokens;
            progress.reply.remember(written);
            if quotes(&out, &progress.added) {
                return Err(quoted().reason.into());
            }
            if !out.is_empty() {
                return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(Some((out, progress)));
            }
        }
    }))
}

async fn record(state: &GatewayState, activity: Activity) -> Result<(), Refusal> {
    let log = Arc::clone(&state.activity);
    blocking(move || log.record(activity))
        .await?
        .map_err(|_: StoreError| {
            Refusal::blocked("activity_unavailable", "the activity log is unavailable")
        })
}

/// Runs CPU-bound or storage work without holding an async thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Refusal> {
    tokio::task::spawn_blocking(work).await.map_err(|_| {
        Refusal::blocked(
            "detection_failed",
            "request blocked, its analysis failed. Nothing was sent",
        )
    })
}

fn client_name(headers: &HeaderMap) -> &'static str {
    let agent = headers
        .get(header::USER_AGENT)
        .map(HeaderValue::as_bytes)
        .unwrap_or_default();
    if agent.starts_with(b"claude-cli/") {
        "claude-code"
    } else if agent.starts_with(b"codex") {
        "codex"
    } else {
        "other"
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}
