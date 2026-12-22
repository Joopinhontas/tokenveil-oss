//! Route table. Each route declares who may call it, and nothing can be added
//! to the server without that declaration.

use axum::extract::{DefaultBodyLimit, FromRequestParts, Request, State};
use axum::handler::Handler;
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method};
use axum::middleware::{from_fn_with_state, Next};
use axum::response::Response;
use axum::routing::{on, MethodFilter, MethodRouter};
use axum::Router;

use crate::api;
use crate::auth::session;
use crate::crypto::token_digest;
use crate::error::{ApiError, ApiResult};
use crate::origin::Origin;
use crate::state::ServerState;
use crate::store::{KeyRefusal, Role, User};

/// Who may call a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Public,
    /// Any signed-in user.
    User,
    Admin,
    /// A program that sends the API key of a user.
    ApiKey,
    /// A coding agent that sends the same key to the gateway.
    Gateway,
}

pub struct Route {
    pub method: Method,
    pub path: &'static str,
    pub access: Access,
    handler: MethodRouter<ServerState>,
}

pub fn route<H: Handler<T, ServerState>, T: 'static>(
    method: Method,
    path: &'static str,
    access: Access,
    handler: H,
) -> Route {
    let filter = match method {
        Method::POST => MethodFilter::POST,
        Method::PATCH => MethodFilter::PATCH,
        Method::PUT => MethodFilter::PUT,
        Method::DELETE => MethodFilter::DELETE,
        _ => MethodFilter::GET,
    };
    Route {
        method,
        path,
        access,
        handler: on(filter, handler),
    }
}

impl Route {
    /// Accepts a body larger than the default of 2 MB. Read after the access
    /// was checked.
    pub fn up_to(mut self, bytes: usize) -> Self {
        self.handler = self.handler.layer(DefaultBodyLimit::max(bytes));
        self
    }
}

/// Method, path and access of every route, for the documentation and for the
/// tests of the access rules.
pub fn route_list() -> Vec<(Method, &'static str, Access)> {
    all()
        .into_iter()
        .map(|route| (route.method, route.path, route.access))
        .collect()
}

fn all() -> Vec<Route> {
    [
        api::health::routes(),
        api::setup::routes(),
        api::session::routes(),
        api::users::routes(),
        api::accounts::routes(),
        api::connect::routes(),
        api::connections::routes(),
        api::connectors::routes(),
        api::conversations::routes(),
        api::directory::routes(),
        api::extension::routes(),
        api::features::routes(),
        api::gateway::routes(),
        api::preferences::routes(),
        api::projects::routes(),
        api::knowledge::routes(),
        api::members::routes(),
        api::memory::routes(),
        api::sso::routes(),
        api::term_lists::routes(),
        api::terms::routes(),
        api::tools::routes(),
        api::entities::routes(),
        api::keys::routes(),
        api::shares::routes(),
        api::share_files::routes(),
        api::chat_files::routes(),
        api::v1::routes(),
        api::journal::routes(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The web application and its API.
pub fn router(state: ServerState) -> Router {
    let mut router = Router::new();
    for route in all() {
        let guard = from_fn_with_state((state.clone(), route.access), guard);
        router = router.route(route.path, route.handler.layer(guard));
    }
    router
        .fallback(crate::web::serve)
        .method_not_allowed_fallback(|| async { ApiError::method_not_allowed() })
        .layer(from_fn_with_state(state.clone(), around))
        .with_state(state)
}

/// Applies to every request, matched or not.
async fn around(State(state): State<ServerState>, mut request: Request, next: Next) -> Response {
    let origin = Origin::of(&request, &state);
    let https = origin.https;
    request.extensions_mut().insert(origin);
    let mut response = next.run(request).await;
    add_security_headers(response.headers_mut(), https);
    response
}

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; \
     style-src 'self'; img-src 'self' data: blob:; font-src 'self'; \
     connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'; \
     object-src 'none'";

fn add_security_headers(headers: &mut HeaderMap, https: bool) {
    let mut set = |name: HeaderName, value: &'static str| {
        headers
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    };
    set(header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY);
    set(header::X_FRAME_OPTIONS, "DENY");
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "same-origin");
    set(
        HeaderName::from_static("permissions-policy"),
        "camera=(), microphone=(), geolocation=()",
    );
    // Answers of the API hold personal data: no shared or disk cache.
    set(header::CACHE_CONTROL, "no-store");
    if https {
        set(header::STRICT_TRANSPORT_SECURITY, "max-age=31536000");
    }
}

async fn guard(
    State((state, access)): State<(ServerState, Access)>,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    if access == Access::ApiKey {
        // No cookie is read here, so another site has nothing to abuse.
        let user = api_key_user(&state, request.headers()).await?;
        request.extensions_mut().insert(CurrentUser(user));
        return Ok(next.run(request).await);
    }
    if access == Access::Gateway {
        let user = gateway_user(&state, request.headers()).await?;
        request.extensions_mut().insert(CurrentUser(user));
        return Ok(next.run(request).await);
    }
    let cross_site = request
        .extensions()
        .get::<Origin>()
        .is_none_or(|origin| origin.cross_site);
    if cross_site {
        return Err(ApiError::forbidden(
            "cross_site",
            "This request comes from another site.",
        ));
    }
    if access != Access::Public {
        let user = session::current_user(&state, request.headers())
            .await?
            .ok_or_else(ApiError::unauthorized)?;
        if access == Access::Admin && user.role != Role::Admin {
            return Err(ApiError::forbidden(
                "admin_only",
                "Reserved for administrators.",
            ));
        }
        request.extensions_mut().insert(CurrentUser(user));
    }
    Ok(next.run(request).await)
}

const API_KEY: &str = "x-tv-api-key";
/// Same name as `tv_gateway::KEY_HEADER`.
const GATEWAY_KEY: &str = "x-tokenveil-key";

async fn api_key_user(state: &ServerState, headers: &HeaderMap) -> ApiResult<User> {
    let key = headers
        .get(API_KEY)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| ApiError::api_key("missing_key", "The header X-TV-API-Key is missing."))?
        .to_owned();
    let digest = token_digest(&key);
    let user = state
        .run(move |store| match store.use_api_key(&key)? {
            Ok(username) => Ok(store.user(&username)?.ok_or(KeyRefusal::Unknown)),
            Err(refusal) => Ok(Err(refusal)),
        })
        .await?
        .map_err(|refusal| match refusal {
            KeyRefusal::Unknown => ApiError::api_key("invalid_key", "This API key is not valid."),
            KeyRefusal::Revoked => ApiError::api_key("revoked_key", "This API key was revoked."),
            KeyRefusal::Expired => ApiError::api_key("expired_key", "This API key has expired."),
            KeyRefusal::Closed => ApiError::api_key(
                "account_closed",
                "The account of this key is closed, or must sign in again.",
            ),
            KeyRefusal::Quota => ApiError::too_many_requests(SECONDS_PER_DAY),
        })?;
    state
        .limits()
        .api_calls
        .attempt(&digest)
        .map_err(ApiError::too_many_requests)?;
    Ok(user)
}

/// Coding agents can only put the key where they put the one of their
/// provider. No quota: one action makes many requests.
async fn gateway_user(state: &ServerState, headers: &HeaderMap) -> ApiResult<User> {
    let text = |name| {
        headers
            .get(name)
            .and_then(|value: &HeaderValue| value.to_str().ok())
    };
    let bearer = text("authorization")
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, key)| key.trim());
    let key = text(GATEWAY_KEY)
        .or(text("x-api-key"))
        .or(bearer)
        .ok_or_else(|| ApiError::api_key("missing_key", "A TokenVeil key is required."))?
        .to_owned();
    state
        .run(move |store| match store.api_key_owner(&key)? {
            Some(username) => store.user(&username),
            None => Ok(None),
        })
        .await?
        .ok_or_else(|| ApiError::api_key("invalid_key", "This API key is not valid."))
}

const SECONDS_PER_DAY: u64 = 86_400;

/// The signed-in user. Only available on routes that require one.
#[derive(Clone)]
pub struct CurrentUser(pub User);

macro_rules! from_extensions {
    ($type:ty) => {
        impl<S: Sync> FromRequestParts<S> for $type {
            type Rejection = ApiError;

            async fn from_request_parts(parts: &mut Parts, _: &S) -> ApiResult<Self> {
                parts
                    .extensions
                    .get::<Self>()
                    .cloned()
                    .ok_or_else(ApiError::unauthorized)
            }
        }
    };
}
from_extensions!(CurrentUser);
from_extensions!(Origin);
