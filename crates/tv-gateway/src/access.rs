//! Who sends a request, and with which credential it goes to the provider.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::{header, HeaderMap, HeaderName, HeaderValue};
use reqwest::Url;
use tv_core::{
    CompanyCredential, Credential, CredentialRequest, KeyVerifier, OutgoingRequest, Secret,
    StoreError, UpstreamAuth, UpstreamCredentials,
};

use crate::headers::{CREDENTIALS, KEY_HEADER};
use crate::provider::{self, Provider, UpstreamError, Upstreams};
use crate::refusal::Refusal;

/// Accounts of a company server.
#[derive(Clone)]
pub struct Accounts {
    pub keys: Arc<dyn KeyVerifier>,
    pub credentials: Arc<dyn UpstreamCredentials>,
}

/// The sender of a request and the provider credentials he sent with it.
pub struct Caller {
    pub user: String,
    /// Set only if he asks to use his own account.
    own: Option<HeaderMap>,
}

impl Caller {
    /// A developer running the gateway for himself.
    pub fn local(headers: &HeaderMap) -> Self {
        Self {
            user: "local".into(),
            own: Some(credentials(headers, None)),
        }
    }

    /// Finds the TokenVeil key. Coding agents can only put it where they put
    /// the key of their provider, so it is accepted there too. The separate
    /// header announces that the other credentials belong to the user's own
    /// account. Without it, they are leftovers to ignore.
    pub fn verified(keys: &dyn KeyVerifier, headers: &HeaderMap) -> Result<Self, Refusal> {
        let verify = |key: &str| {
            keys.verify(key).map_err(|_: StoreError| {
                Refusal::blocked(
                    "settings_unreadable",
                    "request blocked, keys cannot be verified",
                )
            })
        };
        let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let invalid = || Refusal::blocked("invalid_key", "this TokenVeil key is not valid");

        if let Some(key) = text(KEY_HEADER) {
            let user = verify(key)?.ok_or_else(invalid)?;
            let own = credentials(headers, Some(key));
            let own =
                (own.contains_key("authorization") || own.contains_key("x-api-key")).then_some(own);
            return Ok(Self { user, own });
        }
        let candidates = [text("x-api-key"), text("authorization").and_then(bearer)];
        if candidates.iter().all(Option::is_none) {
            return Err(Refusal::blocked(
                "missing_key",
                "a TokenVeil key is required",
            ));
        }
        for key in candidates.into_iter().flatten() {
            if let Some(user) = verify(key)? {
                return Ok(Self { user, own: None });
            }
        }
        Err(without_key(headers).unwrap_or_else(invalid))
    }
}

/// Older versions of Claude Code ignore the setting that adds the TokenVeil key
/// to a personal login: only the login arrives, and no key is wrong.
fn without_key(headers: &HeaderMap) -> Option<Refusal> {
    let client = headers.get(header::USER_AGENT)?.to_str().ok()?;
    client.starts_with("claude-cli/").then(|| {
        Refusal::blocked(
            "invalid_key",
            "no valid TokenVeil key was sent. To use your own account, \
             Claude Code must be version 2.1.341 or later: run `claude update`. \
             Otherwise your key was revoked: run `tokenveil setup claude-code` again",
        )
    })
}

fn bearer(value: &str) -> Option<&str> {
    let (scheme, key) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| key.trim())
}

/// The credentials of the client, except those that hold its TokenVeil key.
fn credentials(headers: &HeaderMap, key: Option<&str>) -> HeaderMap {
    let mut own = HeaderMap::new();
    for name in CREDENTIALS {
        let Some(value) = headers.get(name) else {
            continue;
        };
        let holds_key = key.is_some_and(|key| {
            value
                .to_str()
                .is_ok_and(|value| value == key || bearer(value) == Some(key))
        });
        if !holds_key {
            let mut value = value.clone();
            value.set_sensitive(true);
            own.insert(name, value);
        }
    }
    own
}

/// Where a request goes and how it is authenticated.
pub struct Route {
    pub url: Url,
    auth: Auth,
    /// Company connection in use, if any.
    pub connection: Option<String>,
}

enum Auth {
    Client(HeaderMap),
    Server(UpstreamAuth),
}

/// Asks which credential applies. The answer is followed or the request is
/// blocked: there is no fallback from one account to another.
pub fn route(
    caller: &Caller,
    accounts: Option<&Accounts>,
    upstreams: &Upstreams,
    provider: Provider,
    (path, query): (&str, Option<&str>),
    model: Option<&str>,
) -> Result<Route, Refusal> {
    let url = upstreams.url(provider, path, query);
    let own = caller.own.clone();
    let personal = |auth| Route {
        url: url.clone(),
        auth,
        connection: None,
    };
    let Some(accounts) = accounts else {
        return Ok(personal(Auth::Client(own.unwrap_or_default())));
    };
    let question = CredentialRequest {
        user: &caller.user,
        provider: provider.family(),
        model,
        client_sent_own: own.is_some(),
    };
    let answer = accounts
        .credentials
        .resolve(&question)
        .map_err(unreadable)?;
    match answer {
        Credential::Refused(reason) => Err(Refusal::blocked(
            refusal_code(&reason),
            format!("request blocked, {reason}"),
        )),
        Credential::Personal(None) => own.map(|own| personal(Auth::Client(own))).ok_or_else(|| {
            Refusal::blocked(
                "no_ai_account",
                format!(
                    "request blocked, no account to use. Send your TokenVeil key in the header \
                     {KEY_HEADER}, and your own credential in its usual place"
                ),
            )
        }),
        // Those are API keys, which belong to another host.
        Credential::Company(_) | Credential::Personal(Some(_)) if provider == Provider::ChatGpt => {
            Err(Refusal::blocked(
                "chatgpt_own_account",
                "request blocked, /chatgpt only works with your own ChatGPT login. Use /openai/v1",
            ))
        }
        Credential::Personal(Some(auth)) => Ok(personal(Auth::Server(auth))),
        Credential::Company(company) => Ok(Route {
            url: address(&company, upstreams, provider, (path, query)).map_err(|error| {
                Refusal::blocked("connection_unusable", format!("request blocked, {error}"))
            })?,
            auth: Auth::Server(company.auth),
            connection: Some(company.connection),
        }),
    }
}

/// Accounts the caller may use with each provider, by name, as read by the
/// setup tool of the clients.
pub fn modes(
    user: &str,
    accounts: Option<&Accounts>,
    upstreams: &Upstreams,
) -> Result<BTreeMap<&'static str, Vec<&'static str>>, Refusal> {
    let Some(accounts) = accounts else {
        return Ok([Provider::Anthropic, Provider::OpenAi]
            .map(|provider| (provider.family(), vec!["personal"]))
            .into());
    };
    let mut modes = BTreeMap::new();
    for provider in [Provider::Anthropic, Provider::OpenAi] {
        let mut allowed = Vec::new();
        for own in [false, true] {
            let question = CredentialRequest {
                user,
                provider: provider.family(),
                model: None,
                client_sent_own: own,
            };
            let mode = match accounts
                .credentials
                .resolve(&question)
                .map_err(unreadable)?
            {
                // Some connections only serve the chat.
                Credential::Company(company)
                    if address(&company, upstreams, provider, ("", None)).is_ok() =>
                {
                    "company"
                }
                Credential::Personal(_) => "personal",
                Credential::Company(_) | Credential::Refused(_) => continue,
            };
            if !allowed.contains(&mode) {
                allowed.push(mode);
            }
        }
        modes.insert(provider.family(), allowed);
    }
    Ok(modes)
}

/// The same names as in the API of the server.
fn refusal_code(reason: &tv_core::Refusal) -> &'static str {
    use tv_core::Refusal as Reason;
    match reason {
        Reason::NoConnection => "no_connection",
        Reason::NotAllowed => "connection_not_allowed",
        Reason::PersonalAccountsOff => "personal_accounts_off",
        Reason::ModelNotAllowed => "model_not_allowed",
        Reason::ConnectionUnavailable(_) => "connection_unavailable",
        Reason::Other(_) => "refused",
    }
}

fn unreadable(_: StoreError) -> Refusal {
    Refusal::blocked(
        "settings_unreadable",
        "request blocked, the account settings cannot be read",
    )
}

fn address(
    company: &CompanyCredential,
    upstreams: &Upstreams,
    provider: Provider,
    (path, query): (&str, Option<&str>),
) -> Result<Url, UpstreamError> {
    match &company.base_url {
        Some(base) => provider::company_url(provider, base, path, query),
        None => Ok(upstreams.url(provider, path, query)),
    }
}

/// Whether `bytes` contains one of these credentials. Servers without any
/// authentication come with a short word, which proves nothing.
pub fn quotes(bytes: &[u8], credentials: &[Secret]) -> bool {
    serious(credentials).any(|secret| memchr::memmem::find(bytes, secret.as_bytes()).is_some())
}

/// Length of the end of `text` that can be the beginning of a credential.
pub fn quote_begun(text: &str, credentials: &[Secret]) -> usize {
    serious(credentials)
        .flat_map(|secret| secret.char_indices().map(move |(at, _)| &secret[..at]))
        .filter(|start| text.ends_with(start))
        .map(str::len)
        .max()
        .unwrap_or(0)
}

fn serious(credentials: &[Secret]) -> impl Iterator<Item = &str> {
    const MIN_LEN: usize = 8;
    credentials
        .iter()
        .map(Secret::expose)
        .filter(|secret| secret.len() >= MIN_LEN)
}

impl Route {
    /// Adds the credential to headers that hold none. Returns what was added by
    /// the server, which must never appear in the reply.
    pub fn authenticate(
        &self,
        method: &str,
        headers: &mut HeaderMap,
        body: &[u8],
    ) -> Result<Vec<Secret>, Refusal> {
        let broken = || {
            Refusal::blocked(
                "connection_unusable",
                "request blocked, the credential of the connection is unusable",
            )
        };
        let added = match &self.auth {
            Auth::Client(own) => {
                headers.extend(own.clone());
                return Ok(Vec::new());
            }
            Auth::Server(UpstreamAuth::Bearer(token)) => {
                if token.expose().is_empty() {
                    return Err(broken());
                }
                let value = Secret::new(format!("Bearer {}", token.expose()));
                insert(headers, "authorization", &value).ok_or_else(broken)?;
                return Ok(vec![token.clone()]);
            }
            Auth::Server(UpstreamAuth::Header { name, value }) => {
                vec![(name.clone(), value.clone())]
            }
            Auth::Server(UpstreamAuth::Signed(signer)) => {
                let visible: Vec<(String, String)> = headers
                    .iter()
                    .filter_map(|(name, value)| {
                        Some((name.to_string(), value.to_str().ok()?.to_owned()))
                    })
                    .collect();
                signer
                    .sign(&OutgoingRequest {
                        method,
                        url: self.url.as_str(),
                        headers: &visible,
                        body,
                    })
                    .map_err(|_| broken())?
            }
        };
        for (name, value) in &added {
            insert(headers, name, value).ok_or_else(broken)?;
        }
        // A signature comes with public values, such as its date.
        Ok(added
            .into_iter()
            .filter(|(name, _)| name != "x-amz-date" && name != "x-amz-content-sha256")
            .map(|(_, value)| value)
            .collect())
    }
}

fn insert(headers: &mut HeaderMap, name: &str, value: &Secret) -> Option<()> {
    if value.expose().is_empty() {
        return None;
    }
    let name = HeaderName::from_bytes(name.as_bytes()).ok()?;
    let mut value = HeaderValue::from_str(value.expose()).ok()?;
    value.set_sensitive(true);
    headers.insert(name, value);
    Some(())
}
