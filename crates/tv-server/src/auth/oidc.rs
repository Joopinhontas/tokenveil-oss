//! Single sign-on with any standard OpenID Connect provider: authorization
//! code with PKCE, state and nonce.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use reqwest::{redirect, RequestBuilder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use url::form_urlencoded::{byte_serialize, Serializer as Form};
use url::{Host, Url};

use super::id_token::{verify, Expected, Key, KeySet, Purpose, TokenError};
use crate::crypto::{random_token, token_digest};
use crate::error::{ApiError, ApiResult};
use crate::settings::{stored_secret, Secret};
use crate::state::ServerState;
use crate::store::{now, Closed, OidcLogin, OidcRefusal, Result as DbResult, Role, Store, User};

const SETTINGS: &str = "oidc";
const FLOW: Duration = Duration::from_secs(600);
const MAX_FLOWS: usize = 10_000;
const DISCOVERY: Duration = Duration::from_secs(3600);
const NEW_KEYS: Duration = Duration::from_secs(60);
const MAX_ANSWER: usize = 1 << 20;

/// Connection to an SSO provider. Empty texts mean that the field is not used.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OidcSettings {
    /// Text of the button on the sign-in page.
    pub name: String,
    /// Exactly as the provider writes it in its tokens.
    pub issuer: String,
    pub client_id: String,
    /// `None` for a public client: PKCE protects the exchange.
    #[serde(with = "stored_secret")]
    pub client_secret: Option<Secret>,
    /// Members are administrators, and nobody else who signs in this way.
    /// Empty: the roles are chosen in the application.
    pub admin_group: String,
    /// Only the members of this group may sign in.
    pub user_group: String,
    /// Claim that lists the groups. Dots lead into objects:
    /// `realm_access.roles`.
    pub groups_claim: String,
    /// Separated by spaces.
    pub scopes: String,
    /// Creates the account at the first sign-in.
    pub create_accounts: bool,
    /// How long a session lasts without a new sign-in.
    pub session_hours: u32,
    /// How long the API keys of somebody work without a new sign-in.
    pub key_days: u32,
}

impl Default for OidcSettings {
    fn default() -> Self {
        Self {
            name: "SSO".into(),
            issuer: String::new(),
            client_id: String::new(),
            client_secret: None,
            admin_group: String::new(),
            user_group: String::new(),
            groups_claim: "groups".into(),
            scopes: "openid profile email".into(),
            create_accounts: true,
            session_hours: 12,
            key_days: 7,
        }
    }
}

impl OidcSettings {
    pub fn has_valid_delays(&self) -> bool {
        (1..=720).contains(&self.session_hours) && (1..=365).contains(&self.key_days)
    }

    /// Seconds that a session lasts.
    pub fn session(&self) -> f64 {
        f64::from(self.session_hours.clamp(1, 720)) * 3600.0
    }

    /// Seconds that the keys last after a sign-in.
    pub fn keys(&self) -> f64 {
        f64::from(self.key_days.clamp(1, 365)) * 86_400.0
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoredOidc {
    pub enabled: bool,
    pub settings: OidcSettings,
}

impl Store {
    pub fn oidc(&self) -> DbResult<StoredOidc> {
        Ok(self.setting(SETTINGS)?.unwrap_or_default())
    }

    pub fn save_oidc(&self, oidc: &StoredOidc) -> DbResult<()> {
        self.save_setting(SETTINGS, oidc)?;
        self.trust_sso(&oidc.settings);
        Ok(())
    }
}

/// What an administrator must correct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Setting {
    #[error("single sign-on is off")]
    Off,
    #[error("the issuer and the client ID are needed")]
    Missing,
    #[error(
        "the provider writes its issuer differently: copy it exactly from its page \
         /.well-known/openid-configuration"
    )]
    Issuer,
    #[error("the addresses of the provider must start with https://")]
    Address,
    #[error("the provider has no signing key")]
    NoKey,
}

/// Why nothing could be read from the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Silence {
    #[error("too many sign-ins at once")]
    Busy,
    #[error("it cannot be reached")]
    Network,
    #[error("status {0}")]
    Status(u16),
    #[error("the answer has an unexpected form")]
    Form,
}

/// Why a sign-in failed. The code goes to the sign-in page. Nothing here comes
/// from the provider: its words only go to the log.
#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error(transparent)]
    Settings(#[from] Setting),
    #[error("the provider does not answer: {0}")]
    Unavailable(#[from] Silence),
    #[error("the provider refused the sign-in")]
    Refused,
    #[error("this sign-in has expired or was already used")]
    Expired,
    #[error("the identity is not valid: {0}")]
    Token(#[from] TokenError),
    #[error("this user is not in the required group")]
    NotInGroup,
    #[error("{0:?}")]
    Account(OidcRefusal),
    #[error("internal error")]
    Internal(ApiError),
}

impl OidcError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Settings(_) | Self::Unavailable(_) => "sso_unavailable",
            Self::Refused => "sso_refused",
            Self::Expired => "sso_expired",
            Self::Token(_) => "sso_invalid",
            Self::NotInGroup => "not_in_group",
            Self::Account(OidcRefusal::NameTaken) => "name_taken",
            Self::Account(OidcRefusal::Unknown) => "no_account",
            Self::Account(OidcRefusal::LinkedElsewhere) => "already_linked",
            Self::Internal(_) => "internal",
        }
    }

    /// Whether somebody came back from the provider and was turned away, rather
    /// than a service that fails or an address that anyone can open.
    pub fn is_refusal(&self) -> bool {
        matches!(
            self,
            Self::Refused | Self::Token(_) | Self::NotInGroup | Self::Account(_)
        )
    }

    /// More exact than [`Self::code`], for the administrator who tries the
    /// settings. People who sign in can do nothing about it.
    pub fn cause(&self) -> &'static str {
        match self {
            Self::Settings(Setting::Off | Setting::Missing) => "sso_not_configured",
            Self::Settings(Setting::Issuer) => "sso_issuer_differs",
            Self::Settings(Setting::Address) => "sso_address_invalid",
            Self::Settings(Setting::NoKey) => "sso_no_key",
            Self::Unavailable(Silence::Network) => "sso_unreachable",
            Self::Unavailable(Silence::Status(_) | Silence::Form) => "sso_wrong_answer",
            _ => self.code(),
        }
    }
}

impl From<ApiError> for OidcError {
    fn from(error: ApiError) -> Self {
        Self::Internal(error)
    }
}

type Outcome<T> = Result<T, OidcError>;

#[derive(Debug, Clone, Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    userinfo_endpoint: Option<String>,
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

#[derive(Clone)]
struct Provider {
    read_at: Instant,
    discovery: Arc<Discovery>,
    keys_at: Instant,
    keys: Arc<Vec<Key>>,
}

/// A sign-in between its two requests.
struct Flow {
    since: Instant,
    /// Cookie of the browser that started: an answer caught elsewhere is
    /// useless without it.
    browser: String,
    nonce: String,
    verifier: String,
    redirect_uri: String,
    issuer: String,
    /// Signed-in user who adds this identity to their account.
    link: Option<String>,
}

#[derive(Default)]
pub struct Sso {
    flows: Mutex<HashMap<String, Flow>>,
    provider: tokio::sync::Mutex<Option<Provider>>,
    /// Digests of the logout tokens that were obeyed, and until when the same
    /// one could still end something.
    logouts: Mutex<HashMap<String, f64>>,
}

/// Where to send the browser, and the cookie that it must bring back.
pub struct Departure {
    pub url: String,
    pub cookie: String,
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

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
    #[serde(default)]
    access_token: String,
}

impl Sso {
    pub async fn start(
        &self,
        settings: &OidcSettings,
        redirect_uri: String,
        link: Option<String>,
    ) -> Outcome<Departure> {
        let provider = self.provider(settings).await?;
        let random =
            || random_token().map_err(|error| OidcError::Internal(ApiError::internal(error)));
        let flow = Flow {
            since: Instant::now(),
            browser: random()?,
            nonce: random()?,
            verifier: random()?,
            redirect_uri,
            issuer: settings.issuer.clone(),
            link,
        };
        let state: String = random()?;
        let digest = ring::digest::digest(&ring::digest::SHA256, flow.verifier.as_bytes());
        let mut url = endpoint(&provider.discovery.authorization_endpoint)?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &settings.client_id)
            .append_pair("redirect_uri", &flow.redirect_uri)
            .append_pair("scope", &settings.scopes)
            .append_pair("state", &state)
            .append_pair("nonce", &flow.nonce)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(digest))
            .append_pair("code_challenge_method", "S256");
        let departure = Departure {
            url: url.into(),
            cookie: flow.browser.clone(),
        };
        let mut flows = self.flows.lock().unwrap_or_else(PoisonError::into_inner);
        flows.retain(|_, flow| flow.since.elapsed() < FLOW);
        if flows.len() >= MAX_FLOWS {
            return Err(Silence::Busy.into());
        }
        flows.insert(state, flow);
        Ok(departure)
    }

    /// A state works once, whatever happens next.
    fn take(&self, state: &str, cookie: Option<&str>) -> Outcome<Flow> {
        let mut flows = self.flows.lock().unwrap_or_else(PoisonError::into_inner);
        flows
            .remove(state)
            .filter(|flow| flow.since.elapsed() < FLOW && Some(flow.browser.as_str()) == cookie)
            .ok_or(OidcError::Expired)
    }

    /// Exchanges the code for an identity. Returns its claims.
    async fn identify(
        &self,
        settings: &OidcSettings,
        back: &Return,
        flow: &Flow,
    ) -> Outcome<Map<String, Value>> {
        // The settings changed, or another provider answers in its place.
        let foreign = back.iss.as_ref().is_some_and(|iss| *iss != flow.issuer);
        if flow.issuer != settings.issuer || foreign {
            return Err(OidcError::Expired);
        }
        if back.error.is_some() || back.code.is_empty() {
            return Err(OidcError::Refused);
        }
        let provider = self.provider(settings).await?;
        let tokens: Tokens = read(exchange(settings, &provider.discovery, back, flow)?).await?;
        let purpose = Purpose::SignIn { nonce: &flow.nonce };
        let mut claims = self
            .verified(settings, &provider, &tokens.id_token, purpose)
            .await?;
        let complete = claims.contains_key("preferred_username")
            && claim(&claims, &settings.groups_claim).is_some();
        if let (false, Some(address)) = (complete, &provider.discovery.userinfo_endpoint) {
            let request = client()?
                .get(endpoint(address)?)
                .bearer_auth(&tokens.access_token);
            let more: Map<String, Value> = read(request).await?;
            if more.get("sub") != claims.get("sub") {
                return Err(TokenError::Claim("sub").into());
            }
            for (name, value) in more {
                claims.entry(name).or_insert(value);
            }
        }
        Ok(claims)
    }

    fn obeyed(&self) -> MutexGuard<'_, HashMap<String, f64>> {
        let mut logouts = self.logouts.lock().unwrap_or_else(PoisonError::into_inner);
        logouts.retain(|_, until| *until > now());
        logouts
    }

    /// Claims of a token that the provider signed for this server.
    async fn verified(
        &self,
        settings: &OidcSettings,
        provider: &Provider,
        token: &str,
        purpose: Purpose<'_>,
    ) -> Outcome<Map<String, Value>> {
        let expected = Expected {
            issuer: &settings.issuer,
            client_id: &settings.client_id,
            purpose,
            now: now(),
        };
        Ok(match verify(token, &provider.keys, &expected) {
            Err(TokenError::UnknownKey) => {
                let keys = self.newer_keys(provider).await?;
                verify(token, &keys, &expected)?
            }
            other => other?,
        })
    }

    async fn provider(&self, settings: &OidcSettings) -> Outcome<Provider> {
        let mut known = self.provider.lock().await;
        if let Some(provider) = known.as_ref().filter(|provider| {
            provider.discovery.issuer == settings.issuer && provider.read_at.elapsed() < DISCOVERY
        }) {
            return Ok(provider.clone());
        }
        let provider = discover(settings).await?;
        *known = Some(provider.clone());
        Ok(provider)
    }

    /// The provider may have changed its keys. Asked at most once a minute:
    /// forged tokens must not turn this server against the provider.
    async fn newer_keys(&self, seen: &Provider) -> Outcome<Arc<Vec<Key>>> {
        let mut known = self.provider.lock().await;
        let Some(provider) = known
            .as_mut()
            .filter(|provider| provider.discovery.issuer == seen.discovery.issuer)
        else {
            return Ok(Arc::clone(&seen.keys));
        };
        // The first refresh never waits: the keys read at the start can be old.
        let first = provider.keys_at == provider.read_at;
        if first || provider.keys_at.elapsed() >= NEW_KEYS {
            provider.keys = read_keys(&provider.discovery).await?;
            provider.keys_at = Instant::now();
        }
        Ok(Arc::clone(&provider.keys))
    }
}

async fn discover(settings: &OidcSettings) -> Outcome<Provider> {
    if settings.issuer.is_empty() || settings.client_id.is_empty() {
        return Err(Setting::Missing.into());
    }
    let base = settings.issuer.trim_end_matches('/');
    let address = endpoint(&format!("{base}/.well-known/openid-configuration"))?;
    let discovery: Discovery = read(client()?.get(address)).await?;
    if discovery.issuer != settings.issuer {
        return Err(Setting::Issuer.into());
    }
    let keys = read_keys(&discovery).await?;
    let now = Instant::now();
    Ok(Provider {
        read_at: now,
        discovery: Arc::new(discovery),
        keys_at: now,
        keys,
    })
}

/// Reads the configuration and the keys of the provider.
pub async fn check(settings: &OidcSettings) -> Outcome<()> {
    let provider = discover(settings).await?;
    endpoint(&provider.discovery.authorization_endpoint)?;
    endpoint(&provider.discovery.token_endpoint)?;
    if provider.keys.is_empty() {
        return Err(Setting::NoKey.into());
    }
    Ok(())
}

async fn read_keys(discovery: &Discovery) -> Outcome<Arc<Vec<Key>>> {
    let set: KeySet = read(client()?.get(endpoint(&discovery.jwks_uri)?)).await?;
    Ok(Arc::new(
        set.keys
            .into_iter()
            .filter_map(|key| serde_json::from_value(key).ok())
            .collect(),
    ))
}

/// Request that trades the code for the tokens.
fn exchange(
    settings: &OidcSettings,
    discovery: &Discovery,
    back: &Return,
    flow: &Flow,
) -> Outcome<RequestBuilder> {
    let mut form = Form::new(String::new());
    form.append_pair("grant_type", "authorization_code")
        .append_pair("code", &back.code)
        .append_pair("redirect_uri", &flow.redirect_uri)
        .append_pair("code_verifier", &flow.verifier);
    let mut request = client()?.post(endpoint(&discovery.token_endpoint)?);
    // HTTP Basic is what a provider that says nothing accepts.
    let basic = discovery
        .token_endpoint_auth_methods_supported
        .as_ref()
        .is_none_or(|methods| methods.iter().any(|method| method == "client_secret_basic"));
    match &settings.client_secret {
        Some(secret) if basic => {
            let encoded = |text: &str| byte_serialize(text.as_bytes()).collect::<String>();
            let pair = format!(
                "{}:{}",
                encoded(&settings.client_id),
                encoded(secret.expose())
            );
            let value = format!("Basic {}", STANDARD.encode(pair));
            request = request.header("authorization", value);
        }
        Some(secret) => {
            form.append_pair("client_id", &settings.client_id)
                .append_pair("client_secret", secret.expose());
        }
        None => {
            form.append_pair("client_id", &settings.client_id);
        }
    }
    Ok(request
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form.finish()))
}

/// Encrypted, except on this very machine.
fn endpoint(address: &str) -> Outcome<Url> {
    let url = Url::parse(address).map_err(|_| Setting::Address)?;
    let here = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    if url.scheme() == "https" || (url.scheme() == "http" && here) {
        Ok(url)
    } else {
        Err(Setting::Address.into())
    }
}

fn client() -> Outcome<reqwest::Client> {
    let cannot = |error: &dyn std::fmt::Display| OidcError::Internal(ApiError::internal(error));
    let tls = crate::tls::client_config().map_err(|error| cannot(&error))?;
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        // A redirect could lead the client secret to another host.
        .redirect(redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| cannot(&error))
}

/// The address and the body of a failed request can carry a code or a secret:
/// neither goes into the error.
async fn read<T: DeserializeOwned>(request: RequestBuilder) -> Outcome<T> {
    let failed = |error: reqwest::Error| {
        tracing::warn!(error = %error.without_url(), "the sign-in provider did not answer");
        Silence::Network
    };
    let mut answer = request.send().await.map_err(failed)?;
    let status = answer.status();
    if !status.is_success() {
        return Err(Silence::Status(status.as_u16()).into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > MAX_ANSWER {
            return Err(Silence::Form.into());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| Silence::Form.into())
}

fn claim<'a>(claims: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    // Some providers use an address as a name, dots included.
    claims.get(path).or_else(|| {
        let mut parts = path.split('.');
        let first = claims.get(parts.next()?)?;
        parts.try_fold(first, |value, part| value.get(part))
    })
}

fn groups(claims: &Map<String, Value>, path: &str) -> Vec<String> {
    match claim(claims, path) {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|group| group.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

impl ServerState {
    /// The SSO provider in use, if any.
    pub(crate) async fn oidc(&self) -> ApiResult<Option<OidcSettings>> {
        if let Some(imposed) = self.imposed_oidc() {
            return Ok(Some(imposed.clone()));
        }
        let stored = self.run(Store::oidc).await?;
        Ok(stored.enabled.then_some(stored.settings))
    }
}

/// Somebody who comes back from the provider.
pub struct Arrival {
    pub user: User,
    /// The identity was added to an account that existed.
    pub linked: bool,
    /// Name that the provider gives to its own session, to end ours with it.
    pub session: Option<String>,
}

/// Seconds between the clocks of the provider and of this server.
const CLOCK: f64 = 60.0;

/// The provider tells that a person signed out, or that it closed a session
/// (OpenID Connect Back-Channel Logout). Only what it opened before ends, and
/// a message works once: sent again, it ends nothing that was opened since.
/// Returns how many sessions ended.
pub async fn logout(state: &ServerState, token: &str) -> Outcome<usize> {
    let settings = state.oidc().await?.ok_or(Setting::Off)?;
    let provider = state.sso().provider(&settings).await?;
    let claims = state
        .sso()
        .verified(&settings, &provider, token, Purpose::SignOut)
        .await?;
    let text = |name: &str| claims.get(name).and_then(Value::as_str).map(str::to_owned);
    let (subject, session) = (text("sub"), text("sid").map(|sid| token_digest(&sid)));
    let sent = claims.get("iat").and_then(Value::as_f64);
    let before = sent.ok_or(TokenError::Claim("iat"))? + CLOCK;
    // Without its signature, which can be written in several ways.
    let message = token_digest(token.rsplit_once('.').map_or(token, |(message, _)| message));
    if state.sso().obeyed().contains_key(&message) {
        return Ok(0);
    }
    let ended = state
        .run(move |store| {
            let (subject, session) = (subject.as_deref(), session.as_deref());
            store.end_sso_sessions(&settings.issuer, subject, session, before)
        })
        .await?;
    // Nothing that opens after this date can be ended by it.
    state.sso().obeyed().insert(message, before);
    Ok(ended)
}

/// Finishes a sign-in.
pub async fn finish(state: &ServerState, back: &Return, cookie: Option<&str>) -> Outcome<Arrival> {
    let flow = state.sso().take(&back.state, cookie)?;
    let settings = state.oidc().await?.ok_or(OidcError::Expired)?;
    let claims = state.sso().identify(&settings, back, &flow).await?;
    let text = |name: &str| {
        claims
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let groups = groups(&claims, &settings.groups_claim);
    let member = |group: &String| groups.contains(group);
    let is_admin = !settings.admin_group.is_empty() && member(&settings.admin_group);
    let subject = text("sub").ok_or(TokenError::Claim("sub"))?.to_owned();
    if !settings.user_group.is_empty() && !member(&settings.user_group) && !is_admin {
        let issuer = settings.issuer;
        let left = state
            .run(move |store| store.close_identity(&issuer, &subject, Closed::NotInGroup))
            .await?;
        state.see_off(left);
        return Err(OidcError::NotInGroup);
    }
    let username = text("preferred_username")
        .or_else(|| text("email"))
        .unwrap_or(&subject)
        .to_owned();
    super::check_new_username(&username).map_err(|_| TokenError::Claim("preferred_username"))?;
    let role = (!settings.admin_group.is_empty()).then_some(if is_admin {
        Role::Admin
    } else {
        Role::User
    });
    let linked = flow.link.is_some();
    let session = text("sid").map(str::to_owned);
    let login = OidcLogin {
        issuer: settings.issuer,
        subject,
        username,
        role,
        groups,
        create: settings.create_accounts,
        link: flow.link,
    };
    let user = state
        .run(move |store| store.record_oidc_login(&login))
        .await?
        .map_err(OidcError::Account)?;
    Ok(Arrival {
        user,
        linked,
        session,
    })
}
