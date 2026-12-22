//! Connectors: what the administrators add and review, and the accounts of
//! the users.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

use super::{audited, done, Done};
use crate::connectors::address::Inside;
use crate::connectors::link::Failed;
use crate::connectors::oauth::{Client, Identity, Return};
use crate::connectors::ready::READY;
use crate::connectors::{Auth, Server};
use crate::error::{ApiError, ApiResult};
use crate::json::{Body, Param};
use crate::origin::Origin;
use crate::routes::{route, Access, CurrentUser, Route};
use crate::settings::Secret;
use crate::state::ServerState;
use crate::store::{NewServer, Review, Role, ServerChange, Store};
use crate::tools::code::unseen;

const CALLBACK: &str = "/api/connectors/callback";
const NAME: usize = 60;
const ADDRESS: usize = 500;
const HOSTS: usize = 20;
const SECRET: usize = 8_192;

pub fn routes() -> Vec<Route> {
    use Access::{Admin, User};
    let all = "/api/admin/connectors";
    let one = "/api/admin/connectors/{id}";
    vec![
        route(Method::GET, all, Admin, administered),
        route(Method::POST, all, Admin, add),
        route(Method::PATCH, one, Admin, change),
        route(Method::DELETE, one, Admin, delete),
        route(
            Method::POST,
            "/api/admin/connectors/{id}/refresh",
            Admin,
            refresh,
        ),
        route(
            Method::PUT,
            "/api/admin/connectors/{id}/tools",
            Admin,
            review,
        ),
        route(Method::GET, "/api/connectors", User, mine),
        route(Method::POST, "/api/connectors/{id}/connect", User, connect),
        route(Method::GET, CALLBACK, User, callback),
        route(
            Method::DELETE,
            "/api/connectors/{id}/account",
            User,
            disconnect,
        ),
    ]
}

/// A connector as an administrator sees it. The secrets stay here.
fn described(store: &Store, server: &Server) -> Result<Value, crate::store::DbError> {
    let client = store.connector_client(server.id)?;
    let tools = store.connector_tools(server.id)?;
    let tools = tools.iter().map(|tool| {
        json!({
            "name": tool.definition.name,
            "title": tool.definition.title,
            "description": tool.definition.description,
            "input": tool.definition.input,
            "claims_reading": tool.definition.claims_reading,
            "digest": tool.definition.digest,
            "current": tool.current,
            "known": tool.known,
            "usable": tool.usable,
            "reads": tool.reads,
        })
    });
    Ok(json!({
        "id": server.id,
        "name": server.name,
        "url": server.url.as_str(),
        "host": server.host(),
        "auth": server.auth,
        "enabled": server.enabled,
        "real_values": server.real_values,
        "private_hosts": server.private_hosts,
        "key_set": store.connector_key(server.id)?.is_some(),
        "client_id": client.preset.as_ref().map(|preset| &preset.client_id),
        "issuer": client.issuer,
        "tools": tools.collect::<Vec<_>>(),
    }))
}

async fn one_described(state: &ServerState, id: i64) -> ApiResult<Json<Value>> {
    let described = state
        .run(move |store| match store.connector(id)? {
            Some(server) => Ok(Some(described(store, &server)?)),
            None => Ok(None),
        })
        .await?;
    described.map(Json).ok_or_else(ApiError::not_found)
}

async fn administered(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Value>> {
    let connectors = state
        .run(move |store| {
            let connected = store.connected_since(&user.username)?;
            let connected = |id| connected.iter().any(|(connector, _)| *connector == id);
            let servers = store.connectors()?;
            let all = servers.iter().map(|server| {
                let mut described = described(store, server)?;
                // With their own account, to read what the server offers.
                described["connected"] = connected(server.id).into();
                Ok(described)
            });
            all.collect::<Result<Vec<_>, crate::store::DbError>>()
        })
        .await?;
    Ok(Json(json!({ "connectors": connectors, "ready": READY })))
}

#[derive(Deserialize)]
struct Application {
    client_id: String,
    #[serde(default)]
    client_secret: String,
}

#[derive(Deserialize)]
struct NewConnector {
    name: String,
    url: String,
    auth: Auth,
    #[serde(default)]
    private_hosts: Vec<String>,
    #[serde(default)]
    key: String,
    client: Option<Application>,
}

#[derive(Deserialize)]
struct Change {
    name: Option<String>,
    enabled: Option<bool>,
    real_values: Option<bool>,
    private_hosts: Option<Vec<String>>,
    key: Option<String>,
    /// An empty identifier goes back to the registration by itself. Either
    /// way, the sign-in service is accepted anew.
    client: Option<Application>,
}

fn checked_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    let length = name.chars().count();
    if length == 0 || length > NAME || name.chars().any(|c| unseen(c) || c.is_control()) {
        return Err(ApiError::bad_request(
            "connector_name",
            "Give a name of 1 to 60 characters.",
        ));
    }
    Ok(name.to_owned())
}

/// Exact hosts, without scheme, port nor wildcard.
fn checked_hosts(hosts: &[String]) -> ApiResult<Vec<String>> {
    let wrong = || {
        ApiError::bad_request(
            "connector_hosts",
            "Give exact host names or addresses, such as mcp.example.internal, 20 at most.",
        )
    };
    let hosts = hosts.iter().map(|host| host.trim().to_lowercase());
    let hosts: Vec<String> = hosts.filter(|host| !host.is_empty()).collect();
    let exact = |host: &String| {
        let url = Url::parse(&format!("https://{host}/")).ok();
        let same = url.as_ref().and_then(Url::host_str) == Some(host.as_str());
        let plain = |c: char| c.is_ascii_alphanumeric() || ".-_:[]".contains(c);
        same && host.chars().all(plain)
            && url.is_some_and(|url| tv_providers::check_host(&url).is_ok())
    };
    if hosts.len() > HOSTS || !hosts.iter().all(exact) {
        return Err(wrong());
    }
    Ok(hosts)
}

fn checked_secret(text: &str) -> ApiResult<Option<Secret>> {
    let text = text.trim();
    let plain = text.bytes().all(|byte| byte.is_ascii_graphic());
    if text.len() > SECRET || !plain {
        return Err(ApiError::bad_request(
            "connector_key",
            "A key has no space and no accent.",
        ));
    }
    Ok((!text.is_empty()).then(|| Secret::new(text)))
}

fn checked_client(application: Option<&Application>) -> ApiResult<Client> {
    let given = application.filter(|given| !given.client_id.trim().is_empty());
    let preset = given
        .map(|given| {
            Ok::<_, ApiError>(Identity {
                client_id: given.client_id.trim().to_owned(),
                client_secret: checked_secret(&given.client_secret)?,
                in_form: false,
            })
        })
        .transpose()?;
    Ok(Client {
        preset,
        ..Client::default()
    })
}

async fn add(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Body(new): Body<NewConnector>,
) -> ApiResult<Json<Value>> {
    let private_hosts = checked_hosts(&new.private_hosts)?;
    let url = Url::parse(new.url.trim()).ok().filter(|url| {
        url.fragment().is_none() && url.as_str().len() <= ADDRESS && url.host_str().is_some()
    });
    let url = url.ok_or_else(|| {
        ApiError::bad_request(
            "invalid_address",
            "Type the address of the server, such as https://mcp.example.com/mcp.",
        )
    })?;
    let refused = |_| {
        ApiError::bad_request(
            "connector_address",
            "The address must start with https:// and be public, unless you allow its exact host.",
        )
    };
    Inside::new(&private_hosts).check(&url).map_err(refused)?;
    let key = checked_secret(&new.key)?.filter(|_| new.auth == Auth::Key);
    if new.auth == Auth::Key && key.is_none() {
        return Err(ApiError::bad_request(
            "connector_key_missing",
            "Give the key.",
        ));
    }
    let server = NewServer {
        name: checked_name(&new.name)?,
        auth: new.auth,
        private_hosts,
        key,
        client: checked_client(new.client.as_ref())?,
        url,
    };
    let target = Some(format!("{} ({})", server.name, server.url));
    let id = audited(&state, &user, "connector.add", target, move |store, _| {
        store.add_connector(&server)
    })
    .await?;
    one_described(&state, id).await
}

async fn change(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(wanted): Body<Change>,
) -> ApiResult<Json<Value>> {
    let key = wanted.key.as_deref().map(checked_secret).transpose()?;
    let client = wanted.client.as_ref();
    let change = ServerChange {
        name: wanted.name.as_deref().map(checked_name).transpose()?,
        enabled: wanted.enabled,
        real_values: wanted.real_values,
        private_hosts: wanted
            .private_hosts
            .as_deref()
            .map(checked_hosts)
            .transpose()?,
        key: key.flatten(),
        client: client
            .map(|client| checked_client(Some(client)))
            .transpose()?,
    };
    let mut said = vec![format!("connector {id}")];
    let on = |on| if on { "on" } else { "off" };
    said.extend(change.enabled.map(|v| format!("open: {}", on(v))));
    said.extend(
        change
            .real_values
            .map(|v| format!("real values: {}", on(v))),
    );
    let hosts = change.private_hosts.as_ref();
    said.extend(hosts.map(|hosts| format!("internal hosts: {}", hosts.join(" "))));
    said.extend(change.key.as_ref().map(|_| "new key".to_owned()));
    said.extend(change.client.as_ref().map(|_| "new application".to_owned()));
    let target = Some(said.join(", "));
    let known = audited(
        &state,
        &user,
        "connector.change",
        target,
        move |store, _| store.change_connector(id, &change),
    )
    .await?;
    if !known {
        return Err(ApiError::not_found());
    }
    state.forget_connector(id);
    one_described(&state, id).await
}

async fn delete(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    let target = Some(format!("connector {id}"));
    let accounts = audited(
        &state,
        &user,
        "connector.delete",
        target,
        move |store, _| store.delete_connector(id),
    )
    .await?
    .ok_or_else(ApiError::not_found)?;
    state.forget_connector(id);
    state.revoke_accounts(accounts);
    done()
}

async fn found(state: &ServerState, id: i64) -> ApiResult<Server> {
    let server = state.run(move |store| store.connector(id)).await?;
    server.ok_or_else(ApiError::not_found)
}

/// Asks the server for its tools, with the account of the administrator.
async fn refresh(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> ApiResult<Json<Value>> {
    let server = found(&state, id).await?;
    state.list_connector(&server, &user).await?;
    one_described(&state, id).await
}

#[derive(Deserialize)]
struct ToolReview {
    name: String,
    /// Of the description that was on the screen.
    digest: String,
    usable: bool,
    #[serde(default)]
    reads: bool,
}

#[derive(Deserialize)]
struct Reviews {
    tools: Vec<ToolReview>,
}

async fn review(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    Body(reviews): Body<Reviews>,
) -> ApiResult<Json<Value>> {
    found(&state, id).await?;
    let said = reviews.tools.iter().map(|tool| {
        let word = match (tool.usable, tool.reads) {
            (false, _) => "cut",
            (true, true) => "reads",
            (true, false) => "asks",
        };
        format!("{}: {word}", tool.name)
    });
    let said: String = said.collect::<Vec<_>>().join(", ");
    let target = Some(
        format!("connector {id}, {said}")
            .chars()
            .take(500)
            .collect(),
    );
    let seen = audited(
        &state,
        &user,
        "connector.review",
        target,
        move |store, _| {
            let mut seen = true;
            for tool in reviews.tools {
                let review = Review {
                    tool: tool.name,
                    digest: tool.digest,
                    usable: tool.usable,
                    reads: tool.reads,
                };
                seen &= store.review_tool(id, &review)?;
            }
            Ok(seen)
        },
    )
    .await?;
    if !seen {
        return Err(ApiError::conflict(
            "connector_tool_changed",
            "The service changed a tool in the meantime. Read it again.",
        ));
    }
    one_described(&state, id).await
}

/// The connectors, and which of them the user is connected to.
async fn mine(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
) -> ApiResult<Json<Value>> {
    let all = state
        .run(move |store| {
            let since: HashMap<i64, f64> =
                store.connected_since(&user.username)?.into_iter().collect();
            let servers = store.connectors()?;
            // One that was closed can still be disconnected.
            let shown = servers.into_iter();
            let shown = shown.filter(|server| server.enabled || since.contains_key(&server.id));
            let all = shown.map(|server| {
                let tools = store.connector_tools(server.id)?;
                let tools = tools.iter().filter(|tool| tool.is_open());
                let tools = tools
                    .map(|tool| json!({ "title": tool.definition.title, "reads": tool.reads }));
                let at = since.get(&server.id);
                Ok(json!({
                    "id": server.id,
                    "name": server.name,
                    "host": server.host(),
                    "auth": server.auth,
                    "open": server.enabled,
                    "real_values": server.real_values,
                    // Nothing to do for those that need no account.
                    "connected": server.auth != Auth::Account || at.is_some(),
                    "connected_at": at,
                    "tools": tools.collect::<Vec<_>>(),
                }))
            });
            all.collect::<Result<Vec<_>, crate::store::DbError>>()
        })
        .await?;
    Ok(Json(json!({ "connectors": all })))
}

/// Where the browser comes back.
fn redirect_uri(state: &ServerState, origin: &Origin) -> String {
    match state.public_url() {
        Some(url) => format!("{}{CALLBACK}", url.as_str().trim_end_matches('/')),
        None => {
            let scheme = if origin.https { "https" } else { "http" };
            format!("{scheme}://{}{CALLBACK}", origin.host)
        }
    }
}

/// A POST, so that another site cannot start it.
async fn connect(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
    origin: Origin,
) -> ApiResult<Json<Value>> {
    let server = found(&state, id).await?;
    // An administrator reads the tools before anybody can use them.
    if server.auth != Auth::Account || !(server.enabled || user.role == Role::Admin) {
        return Err(ApiError::not_found());
    }
    let redirect_uri = redirect_uri(&state, &origin);
    let url = state
        .start_connection(&server, &user.username, redirect_uri)
        .await?;
    Ok(Json(json!({ "url": url })))
}

/// The browser is in the middle of a navigation: the outcome goes to a page.
async fn callback(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Query(back): Query<Return>,
) -> Response {
    let (page, outcome) = match state.finish_connection(&back, &user).await {
        Ok(server) => {
            let target = Some(format!("{} ({})", server.name, server.host()));
            let kept = audited(&state, &user, "connector.connect", target, |_, _| Ok(())).await;
            // The account is kept even if the tools cannot be read now.
            if let Err(Failed::Trouble(trouble)) = state.list_connector(&server, &user).await {
                tracing::warn!(
                    code = trouble.code(),
                    "the tools of a connector were not read"
                );
            }
            let page = if server.enabled { "settings" } else { "admin" };
            (page, kept.map_or("internal", |()| "connected"))
        }
        Err(Failed::Trouble(trouble)) => ("settings", trouble.code()),
        Err(Failed::Here(error)) => ("settings", error.code()),
    };
    let to = format!("/#/{page}/connectors/{outcome}");
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

async fn disconnect(
    State(state): State<ServerState>,
    CurrentUser(user): CurrentUser,
    Param(id): Param<i64>,
) -> Done {
    if !state.disconnect(id, &user.username).await? {
        return Err(ApiError::not_found());
    }
    let target = Some(format!("connector {id}"));
    audited(&state, &user, "connector.disconnect", target, |_, _| Ok(())).await?;
    done()
}
