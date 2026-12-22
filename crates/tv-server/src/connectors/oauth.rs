//! Signs a user in at a connector: OAuth 2.1 with PKCE, as the Model Context
//! Protocol asks, from the server alone.
//!
//! The server names its sign-in service, and that service names its own
//! addresses. Each of them goes through the same control as the server, no
//! redirect is followed, and the service of the first time is the only one
//! that is ever used: a server that changes its mind cannot collect the
//! identity of this application, nor the accounts.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use reqwest::{RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::form_urlencoded::{byte_serialize, Serializer as Form};
use url::Url;

use super::address::Inside;
use super::mcp::{body, challenge, unreachable, Peer};
use super::{Server, Trouble};
use crate::crypto::random_token;
use crate::settings::{stored_secret, Secret};
use crate::store::now;

const FLOW: Duration = Duration::from_secs(600);
const MAX_FLOWS: usize = 10_000;
const FLOWS_PER_USER: usize = 20;
const LIMIT: Duration = Duration::from_secs(15);
const LARGEST: usize = 256 * 1024;
const TOKEN: usize = 16 * 1024;
/// A token is renewed a little before it ends.
const MARGIN: f64 = 60.0;

/// What this application is for the sign-in service of one connector.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Client {
    /// The service of the first sign-in. The only one accepted since.
    pub issuer: Option<String>,
    /// Given by an administrator, for a service where applications are
    /// registered by hand.
    pub preset: Option<Identity>,
    /// Registered by itself, for one address of return.
    pub registered: Option<(String, Identity)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub client_id: String,
    #[serde(with = "stored_secret", default)]
    pub client_secret: Option<Secret>,
    /// The secret goes into the form, and not into the header.
    #[serde(default)]
    pub in_form: bool,
}

/// The account of one user at one connector. It holds all that is needed to
/// renew it and to revoke it, whatever the connector became since.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    #[serde(with = "stored_secret")]
    access: Option<Secret>,
    #[serde(with = "stored_secret")]
    refresh: Option<Secret>,
    expires_at: Option<f64>,
    /// What the token is for.
    resource: String,
    token_endpoint: String,
    revocation_endpoint: Option<String>,
    identity: Identity,
    private_hosts: Vec<String>,
}

impl Account {
    pub fn token(&self) -> Option<&Secret> {
        self.access.as_ref()
    }

    pub fn is_fresh(&self) -> bool {
        self.expires_at.is_none_or(|end| now() + MARGIN < end)
    }
}

/// A sign-in between its two requests.
pub struct Flow {
    since: Instant,
    username: String,
    connector: i64,
    verifier: String,
    redirect_uri: String,
    service: Service,
    identity: Identity,
    resource: String,
}

/// The sign-in service of a connector.
#[derive(Debug, Clone)]
struct Service {
    issuer: String,
    authorization: Url,
    token: Url,
    registration: Option<Url>,
    revocation: Option<Url>,
    /// How it wants the secret of an application.
    methods: Option<Vec<String>>,
    /// It promises to say who it is when the browser comes back.
    names_itself: bool,
    offline: bool,
}

/// Query of the request that brings the browser back.
#[derive(Deserialize)]
pub struct Return {
    #[serde(default)]
    state: String,
    #[serde(default)]
    code: String,
    error: Option<String>,
    iss: Option<String>,
}

#[derive(Default)]
pub struct Flows(Mutex<HashMap<String, Flow>>);

/// Where to send the browser, and what has to be remembered of this
/// application.
pub struct Departure {
    pub url: String,
    pub client: Client,
}

impl Flows {
    /// Prepares the sign-in of `username`.
    pub async fn start(
        &self,
        http: &reqwest::Client,
        server: &Server,
        mut client: Client,
        username: &str,
        redirect_uri: String,
    ) -> Result<Departure, Trouble> {
        let inside = server.inside();
        let (service, resource, scope) = discover(http, &inside, server).await?;
        if client.issuer.get_or_insert_with(|| service.issuer.clone()) != &service.issuer {
            return Err(Trouble::Issuer);
        }
        let known = client.registered.as_ref();
        let known = known.filter(|(address, _)| *address == redirect_uri);
        let identity = match (&client.preset, known) {
            (Some(preset), _) => preset.clone(),
            (None, Some((_, identity))) => identity.clone(),
            (None, None) => {
                let identity = register(http, &inside, &service, &redirect_uri).await?;
                client.registered = Some((redirect_uri.clone(), identity.clone()));
                identity
            }
        };
        let random = || random_token().map_err(|_| Trouble::Unexpected);
        let (state, verifier) = (random()?, random()?);
        let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
        let mut url = service.authorization.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &identity.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("state", &state)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(digest))
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &resource);
        let scope = match (scope, service.offline) {
            (Some(scope), true) if !scope.split(' ').any(|one| one == "offline_access") => {
                Some(format!("{scope} offline_access"))
            }
            (scope, _) => scope,
        };
        if let Some(scope) = scope {
            url.query_pairs_mut().append_pair("scope", &scope);
        }
        let flow = Flow {
            since: Instant::now(),
            username: username.to_owned(),
            connector: server.id,
            verifier,
            redirect_uri,
            service,
            identity,
            resource,
        };
        let mut flows = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        flows.retain(|_, flow| flow.since.elapsed() < FLOW);
        let own = flows.values().filter(|flow| flow.username == username);
        if own.count() >= FLOWS_PER_USER || flows.len() >= MAX_FLOWS {
            return Err(Trouble::Busy);
        }
        flows.insert(state, flow);
        Ok(Departure {
            url: url.into(),
            client,
        })
    }

    /// A state works once, whatever happens next, and only for the user who
    /// started: somebody else who is sent here gives their account to nobody.
    pub fn take(&self, back: &Return, username: &str) -> Result<Flow, Trouble> {
        let mut flows = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let flow = flows.remove(&back.state).ok_or(Trouble::SignIn)?;
        if flow.since.elapsed() < FLOW && flow.username == username {
            Ok(flow)
        } else {
            Err(Trouble::SignIn)
        }
    }
}

impl Flow {
    pub fn connector(&self) -> i64 {
        self.connector
    }

    /// Exchanges the code for an account.
    pub async fn finish(
        self,
        http: &reqwest::Client,
        server: &Server,
        back: &Return,
    ) -> Result<Account, Trouble> {
        // Another service answers in its place, or could.
        let right = match &back.iss {
            Some(iss) => *iss == self.service.issuer,
            None => !self.service.names_itself,
        };
        if !right || back.error.is_some() || back.code.is_empty() {
            return Err(Trouble::SignIn);
        }
        let mut account = Account {
            access: None,
            refresh: None,
            expires_at: None,
            resource: self.resource.clone(),
            token_endpoint: self.service.token.into(),
            revocation_endpoint: self.service.revocation.map(Into::into),
            identity: self.identity,
            private_hosts: server.private_hosts.clone(),
        };
        let form = [
            ("grant_type", "authorization_code"),
            ("code", &back.code),
            ("redirect_uri", &self.redirect_uri),
            ("code_verifier", &self.verifier),
            ("resource", &self.resource),
        ];
        account.ask(http, &form).await?;
        Ok(account)
    }
}

impl Account {
    /// Asks for tokens, and keeps them.
    async fn ask(&mut self, http: &reqwest::Client, form: &[(&str, &str)]) -> Result<(), Trouble> {
        let request = self.request(http, &self.token_endpoint, form)?;
        let (status, answer) = exchange(request).await?;
        match status.as_u16() {
            200..=299 => {}
            400 | 401 => return Err(Trouble::SignIn),
            _ => return Err(Trouble::Refused),
        }
        let bearer = answer["token_type"].as_str();
        if !bearer.is_some_and(|kind| kind.eq_ignore_ascii_case("bearer")) {
            return Err(Trouble::Unexpected);
        }
        self.access = Some(token(&answer["access_token"])?);
        self.expires_at = answer["expires_in"].as_f64().map(|seconds| now() + seconds);
        // A service that does not change it says nothing.
        if !answer["refresh_token"].is_null() {
            self.refresh = Some(token(&answer["refresh_token"])?);
        }
        Ok(())
    }

    /// New tokens. [`Trouble::SignIn`] when only the user can get them.
    pub async fn renew(&mut self, http: &reqwest::Client) -> Result<(), Trouble> {
        let refresh = self.refresh.clone().ok_or(Trouble::SignIn)?;
        let resource = self.resource.clone();
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.expose()),
            ("resource", &resource),
        ];
        self.ask(http, &form).await
    }

    /// Tells the service to forget the tokens. They are gone from here
    /// whatever it answers.
    pub async fn revoke(self, http: &reqwest::Client) {
        let Some(endpoint) = &self.revocation_endpoint else {
            return;
        };
        let tokens = [
            (&self.refresh, "refresh_token"),
            (&self.access, "access_token"),
        ];
        for (token, kind) in tokens {
            let Some(token) = token else {
                continue;
            };
            let form = [("token", token.expose()), ("token_type_hint", kind)];
            let revoked = async { exchange(self.request(http, endpoint, &form)?).await };
            match revoked.await {
                Ok((status, _)) if status.is_success() => {}
                _ => tracing::warn!("a connector did not confirm that a token is revoked"),
            }
        }
    }

    pub fn allow(&mut self, private_hosts: &[String]) {
        self.private_hosts = private_hosts.to_vec();
    }

    pub fn inside(&self) -> Inside {
        Inside::new(&self.private_hosts)
    }

    /// A form sent as this application.
    fn request(
        &self,
        http: &reqwest::Client,
        endpoint: &str,
        pairs: &[(&str, &str)],
    ) -> Result<RequestBuilder, Trouble> {
        let url = checked(&self.inside(), endpoint)?;
        let mut form = Form::new(String::new());
        form.extend_pairs(pairs);
        let mut request = http.post(url);
        match &self.identity.client_secret {
            Some(secret) if !self.identity.in_form => {
                let encoded = |text: &str| byte_serialize(text.as_bytes()).collect::<String>();
                let pair = format!(
                    "{}:{}",
                    encoded(&self.identity.client_id),
                    encoded(secret.expose())
                );
                request =
                    request.header("authorization", format!("Basic {}", STANDARD.encode(pair)));
            }
            secret => {
                form.append_pair("client_id", &self.identity.client_id);
                if let Some(secret) = secret {
                    form.append_pair("client_secret", secret.expose());
                }
            }
        }
        Ok(request
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept", "application/json")
            .body(form.finish()))
    }
}

/// A token that can go into a header.
fn token(value: &Value) -> Result<Secret, Trouble> {
    let text = value.as_str().unwrap_or_default();
    let plain = text.bytes().all(|byte| byte.is_ascii_graphic());
    if text.is_empty() || text.len() > TOKEN || !plain {
        return Err(Trouble::Unexpected);
    }
    Ok(Secret::new(text))
}

fn checked(inside: &Inside, address: &str) -> Result<Url, Trouble> {
    let url = Url::parse(address).map_err(|_| Trouble::Address)?;
    inside.check(&url)?;
    Ok(url)
}

/// Sends a request and reads the JSON that answers it. Nothing of it goes to
/// the log: it can hold a token.
async fn exchange(request: RequestBuilder) -> Result<(StatusCode, Value), Trouble> {
    let work = async {
        let answer = request.send().await.map_err(unreachable)?;
        let status = answer.status();
        if status.is_redirection() {
            return Err(Trouble::Redirected);
        }
        let body = body(answer, LARGEST).await?;
        Ok((status, serde_json::from_slice(&body).unwrap_or_default()))
    };
    tokio::time::timeout(LIMIT, work)
        .await
        .map_err(|_| Trouble::Timeout)?
}

/// A document that may not exist.
async fn document(
    http: &reqwest::Client,
    inside: &Inside,
    url: Url,
) -> Result<Option<Value>, Trouble> {
    inside.check(&url)?;
    let request = http.get(url).header("accept", "application/json");
    let (status, answer) = exchange(request).await?;
    match status.as_u16() {
        200 if answer.is_object() => Ok(Some(answer)),
        200 | 400..=499 => Ok(None),
        _ => Err(Trouble::Refused),
    }
}

/// `/.well-known/<name>` of an address, before its path when there is one.
fn well_known(of: &Url, name: &str, path: &str) -> Url {
    let mut url = of.clone();
    url.set_query(None);
    url.set_fragment(None);
    url.set_path(&format!(
        "/.well-known/{name}{}",
        path.trim_end_matches('/')
    ));
    url
}

/// The sign-in service of a server, what its tokens are for, and the rights
/// to ask for.
async fn discover(
    http: &reqwest::Client,
    inside: &Inside,
    server: &Server,
) -> Result<(Service, String, Option<String>), Trouble> {
    let peer = Peer {
        client: http,
        inside,
        url: &server.url,
        token: None,
    };
    let asked = challenge(&peer).await?.unwrap_or_default();
    let mut described = None;
    if let Some(address) = parameter(&asked, "resource_metadata") {
        let url = checked(inside, &address)?;
        // The server speaks for itself, not for another one.
        if url.origin() != server.url.origin() {
            return Err(Trouble::Unsafe);
        }
        described = document(http, inside, url).await?;
    }
    for path in [server.url.path(), ""] {
        if described.is_none() {
            let url = well_known(&server.url, "oauth-protected-resource", path);
            described = document(http, inside, url).await?;
        }
    }
    let mut scope = parameter(&asked, "scope");
    let (issuer, resource) = match &described {
        Some(described) => {
            let resource = described["resource"].as_str().ok_or(Trouble::Unexpected)?;
            if !covers(resource, &server.url) {
                return Err(Trouble::Unsafe);
            }
            let supported = described["scopes_supported"].as_array();
            scope = scope.or_else(|| {
                let names: Vec<&str> = supported?.iter().filter_map(Value::as_str).collect();
                (!names.is_empty()).then(|| names.join(" "))
            });
            let issuer = described["authorization_servers"][0].as_str();
            (
                issuer.ok_or(Trouble::Unexpected)?.to_owned(),
                resource.to_owned(),
            )
        }
        // Servers older than that document sign people in by themselves.
        None => (
            server.url.origin().ascii_serialization(),
            server.url.to_string(),
        ),
    };
    let service = service(http, inside, &issuer).await?;
    Ok((service, resource, scope))
}

/// Whether a token for `resource` is meant for this server.
fn covers(resource: &str, server: &Url) -> bool {
    let Ok(resource) = Url::parse(resource) else {
        return false;
    };
    let path = resource.path().trim_end_matches('/');
    resource.origin() == server.origin()
        && server
            .path()
            .strip_prefix(path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

async fn service(
    http: &reqwest::Client,
    inside: &Inside,
    issuer: &str,
) -> Result<Service, Trouble> {
    let url = checked(inside, issuer)?;
    let path = url.path().trim_end_matches('/').to_owned();
    let mut places = vec![
        well_known(&url, "oauth-authorization-server", &path),
        well_known(&url, "openid-configuration", &path),
    ];
    if !path.is_empty() {
        let mut after = url.clone();
        after.set_path(&format!("{path}/.well-known/openid-configuration"));
        places.push(after);
    }
    let mut found = None;
    for place in places {
        found = document(http, inside, place).await?;
        if found.is_some() {
            break;
        }
    }
    let found = found.ok_or(Trouble::Unexpected)?;
    // Letter for letter: anything else lets a service pose as another.
    if found["issuer"].as_str() != Some(issuer) {
        return Err(Trouble::Unsafe);
    }
    let holds = |list: &str, word: &str| {
        let list = found[list].as_array();
        list.is_some_and(|list| list.iter().any(|one| one == word))
    };
    if !holds("code_challenge_methods_supported", "S256") {
        return Err(Trouble::Unsafe);
    }
    let address = |name: &str| {
        let address = found[name].as_str();
        address.map(|address| checked(inside, address)).transpose()
    };
    let methods = found["token_endpoint_auth_methods_supported"].as_array();
    Ok(Service {
        issuer: issuer.to_owned(),
        authorization: address("authorization_endpoint")?.ok_or(Trouble::Unexpected)?,
        token: address("token_endpoint")?.ok_or(Trouble::Unexpected)?,
        registration: address("registration_endpoint")?,
        revocation: address("revocation_endpoint")?,
        methods: methods.map(|methods| {
            let names = methods.iter().filter_map(Value::as_str);
            names.map(str::to_owned).collect()
        }),
        names_itself: found["authorization_response_iss_parameter_supported"] == true,
        offline: holds("scopes_supported", "offline_access"),
    })
}

/// Registers this application by itself.
async fn register(
    http: &reqwest::Client,
    inside: &Inside,
    service: &Service,
    redirect_uri: &str,
) -> Result<Identity, Trouble> {
    let url = service.registration.clone().ok_or(Trouble::Registration)?;
    inside.check(&url)?;
    let accepts = |method: &str| {
        let methods = service.methods.as_ref();
        methods.is_none_or(|methods| methods.iter().any(|one| one == method))
    };
    let ways = ["none", "client_secret_basic", "client_secret_post"];
    let way = ways.into_iter().find(|way| accepts(way));
    let wanted = json!({
        "client_name": "TokenVeil",
        "application_type": "web",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": way.ok_or(Trouble::Registration)?,
    });
    let request = http
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(wanted.to_string());
    let (status, answer) = exchange(request).await?;
    if !status.is_success() {
        return Err(Trouble::Registration);
    }
    let client_id = answer["client_id"].as_str().unwrap_or_default();
    if client_id.is_empty() || client_id.len() > TOKEN {
        return Err(Trouble::Unexpected);
    }
    let secret = answer["client_secret"].as_str();
    let secret = secret.filter(|secret| !secret.is_empty() && secret.len() <= TOKEN);
    let decided = answer["token_endpoint_auth_method"].as_str().or(way);
    Ok(Identity {
        client_id: client_id.to_owned(),
        client_secret: secret.filter(|_| decided != Some("none")).map(Secret::new),
        in_form: decided == Some("client_secret_post"),
    })
}

/// A parameter of a `WWW-Authenticate: Bearer` header.
fn parameter(header: &str, name: &str) -> Option<String> {
    let (scheme, mut rest) = header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    while let Some((key, value)) = rest.split_once('=') {
        let value = value.trim_start();
        let (value, after) = match value.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => value.split_once(',').unwrap_or((value, "")),
        };
        if key.trim_matches([' ', ',']).eq_ignore_ascii_case(name) {
            return Some(value.trim().to_owned());
        }
        rest = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_read() {
        let header = "Bearer realm=\"a, b\", error=invalid_token, \
                      resource_metadata=\"https://a.example/x\", scope=\"files:read b\"";
        let read = |name| parameter(header, name);
        assert_eq!(read("resource_metadata").unwrap(), "https://a.example/x");
        assert_eq!(read("scope").unwrap(), "files:read b");
        assert_eq!(read("error").unwrap(), "invalid_token");
        assert_eq!(read("none"), None);
        assert_eq!(parameter("Basic realm=\"x\"", "realm"), None);
        assert_eq!(parameter("", "realm"), None);
    }

    #[test]
    fn a_token_for_another_server_is_not_asked_for() {
        let server = Url::parse("https://a.example/team/mcp").unwrap();
        for resource in [
            "https://a.example/team/mcp",
            "https://a.example/team/",
            "https://a.example",
        ] {
            assert!(covers(resource, &server), "{resource}");
        }
        for resource in [
            "https://b.example/team/mcp",
            "http://a.example/team/mcp",
            "https://a.example:8443/team/mcp",
            "https://a.example/tea",
            "https://a.example/team/mcp/more",
            "mcp",
        ] {
            assert!(!covers(resource, &server), "{resource}");
        }
    }

    #[test]
    fn a_stored_account_shows_no_token() {
        let account = Account {
            access: Some(Secret::new("at-1")),
            refresh: Some(Secret::new("rt-1")),
            expires_at: None,
            resource: "https://a.example".into(),
            token_endpoint: "https://a.example/token".into(),
            revocation_endpoint: None,
            identity: Identity {
                client_id: "c".into(),
                client_secret: Some(Secret::new("cs-1")),
                in_form: false,
            },
            private_hosts: Vec::new(),
        };
        let shown = format!("{account:?}");
        assert!(!shown.contains("at-1") && !shown.contains("rt-1") && !shown.contains("cs-1"));
        let stored = serde_json::to_string(&account).unwrap();
        let read: Account = serde_json::from_str(&stored).unwrap();
        assert_eq!(read.token().unwrap().expose(), "at-1");
    }
}
