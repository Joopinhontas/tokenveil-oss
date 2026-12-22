use std::collections::HashMap;
use std::error::Error as StdError;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER};
use reqwest::{redirect, RequestBuilder, Response};
use ring::digest;
use rustls_platform_verifier::BuilderVerifierExt;
use serde::de::DeserializeOwned;
use url::{Host, Url};

use tv_core::{OutgoingRequest, UpstreamAuth};

use crate::{ProviderError, Secret};

const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;
const MAX_ERROR_BYTES: usize = 64 * 1024;
/// Tokens are renewed this long before they expire, so that one never expires
/// between its use and its arrival.
const RENEW_BEFORE: Duration = Duration::from_secs(300);

/// How long to wait for a provider.
#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    /// From the request to the first byte of the reply. Reasoning models can
    /// think for minutes before they write.
    pub first_byte: Duration,
    /// Longest silence inside a reply.
    pub idle: Duration,
    /// Whole duration of short calls: verification, model list, tokens.
    pub short_call: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            first_byte: Duration::from_secs(300),
            idle: Duration::from_secs(300),
            short_call: Duration::from_secs(30),
        }
    }
}

/// A short-lived token obtained from a long-lived credential.
#[derive(Clone)]
pub(crate) struct AccessToken {
    pub(crate) value: Secret,
    pub(crate) expires: Instant,
}

type TokenKey = [u8; 32];
type TokenSlot = Arc<tokio::sync::Mutex<Option<AccessToken>>>;

/// Connections and short-lived tokens shared by every account. Build one per
/// process and clone it freely.
#[derive(Clone)]
pub struct Client {
    cloud: reqwest::Client,
    local: reqwest::Client,
    timeouts: Timeouts,
    tokens: Arc<Mutex<HashMap<TokenKey, TokenSlot>>>,
}

impl Client {
    pub fn new(timeouts: Timeouts) -> Result<Self, ProviderError> {
        Self::build(timeouts, true)
    }

    pub(crate) fn build(timeouts: Timeouts, https_only: bool) -> Result<Self, ProviderError> {
        // The alternative to ring, aws-lc, needs a C toolchain and cmake.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| ProviderError::Protocol("the HTTPS client cannot start"))?
            // Its only failure is an empty certificate store.
            .with_platform_verifier()
            .map_err(|_| ProviderError::NoAuthorities)?
            .with_no_client_auth();
        let base = || {
            reqwest::Client::builder()
                .tls_backend_preconfigured(tls.clone())
                .dns_resolver(GuardedResolver)
                // A redirect could lead credentials to another host.
                .redirect(redirect::Policy::none())
                .connect_timeout(timeouts.connect)
                .user_agent("tokenveil")
        };
        let finish = |builder: reqwest::ClientBuilder| {
            builder
                .build()
                .map_err(|_| ProviderError::Protocol("the HTTP client cannot start"))
        };
        Ok(Self {
            cloud: finish(base().https_only(https_only))?,
            // A proxy would resolve the name itself, out of reach of the
            // address filter.
            local: finish(base().no_proxy())?,
            timeouts,
            tokens: Arc::default(),
        })
    }

    /// A client for another service of the company, at an address chosen by an
    /// administrator. It follows no redirect, uses no proxy, and refuses the
    /// addresses where clouds serve machine credentials, whatever name leads
    /// there.
    pub fn for_company_service(timeouts: Timeouts) -> Result<reqwest::Client, ProviderError> {
        Self::build(timeouts, true).map(|client| client.local)
    }

    /// For the fixed hosts of cloud providers. Honours `HTTPS_PROXY`.
    pub(crate) fn cloud(&self) -> &reqwest::Client {
        &self.cloud
    }

    /// For addresses chosen by an administrator.
    pub(crate) fn local(&self) -> &reqwest::Client {
        &self.local
    }

    pub(crate) fn timeouts(&self) -> Timeouts {
        self.timeouts
    }

    /// Sends a short call and returns the body of a successful reply.
    pub(crate) async fn bytes(
        &self,
        request: RequestBuilder,
        secrets: &[&str],
    ) -> Result<Vec<u8>, ProviderError> {
        let call = async {
            let response = request.send().await.map_err(|e| transport_error(&e))?;
            let mut response = check(response, secrets).await?;
            read_up_to(&mut response, MAX_JSON_BYTES)
                .await?
                .ok_or(ProviderError::Protocol("the reply is too large"))
        };
        tokio::time::timeout(self.timeouts.short_call, call)
            .await
            .map_err(|_| ProviderError::Timeout)?
    }

    pub(crate) async fn json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        secrets: &[&str],
    ) -> Result<T, ProviderError> {
        let body = self.bytes(request, secrets).await?;
        serde_json::from_slice(&body)
            .map_err(|_| ProviderError::Protocol("the reply is not the expected JSON"))
    }

    /// Like [`Self::json`], with the credential of an account.
    pub(crate) async fn json_as<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        auth: &UpstreamAuth,
    ) -> Result<T, ProviderError> {
        let secrets: Vec<&str> = exposed(auth).map(Secret::expose).into_iter().collect();
        self.json(authenticate(request, auth)?, &secrets).await
    }

    /// Sends a chat request and returns the reply once its headers arrived.
    pub(crate) async fn stream(
        &self,
        request: RequestBuilder,
        content_type: &str,
        auth: &UpstreamAuth,
    ) -> Result<Response, ProviderError> {
        let secrets: Vec<&str> = exposed(auth).map(Secret::expose).into_iter().collect();
        let request = authenticate(request, auth)?;
        let call = async {
            let response = request.send().await.map_err(|e| transport_error(&e))?;
            check(response, &secrets).await
        };
        let response = tokio::time::timeout(self.timeouts.first_byte, call)
            .await
            .map_err(|_| ProviderError::Timeout)??;
        let found = response.headers().get(CONTENT_TYPE);
        match found.and_then(|v| v.to_str().ok()) {
            Some(found) if found.starts_with(content_type) => Ok(response),
            _ => Err(ProviderError::Protocol("the reply is not a stream")),
        }
    }

    /// The token kept for `identity`, or a new one. Concurrent callers wait
    /// for a single renewal. `identity` holds everything that defines the
    /// token, long-lived credential included, so a replaced credential never
    /// meets the token of the old one.
    pub(crate) async fn token<F>(
        &self,
        identity: &[&str],
        renew: impl FnOnce() -> F,
    ) -> Result<Secret, ProviderError>
    where
        F: Future<Output = Result<AccessToken, ProviderError>>,
    {
        let slot = {
            let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
            // Slots nobody holds and whose token is over are useless.
            tokens.retain(|_, slot| {
                Arc::strong_count(slot) > 1
                    || slot
                        .try_lock()
                        .is_ok_and(|t| t.as_ref().is_some_and(usable))
            });
            Arc::clone(tokens.entry(token_key(identity)).or_default())
        };
        let mut token = slot.lock().await;
        if let Some(token) = token.as_ref().filter(|t| usable(t)) {
            return Ok(token.value.clone());
        }
        let fresh = renew().await?;
        let value = fresh.value.clone();
        *token = Some(fresh);
        Ok(value)
    }

    /// Drops the kept token, because it was refused or a check must be real.
    pub(crate) fn forget_token(&self, identity: &[&str]) {
        let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        tokens.remove(&token_key(identity));
    }
}

fn usable(token: &AccessToken) -> bool {
    token.expires > Instant::now() + RENEW_BEFORE
}

fn token_key(identity: &[&str]) -> TokenKey {
    let mut context = digest::Context::new(&digest::SHA256);
    for part in identity {
        context.update(&(part.len() as u64).to_le_bytes());
        context.update(part.as_bytes());
    }
    let mut key = TokenKey::default();
    key.copy_from_slice(context.finish().as_ref());
    key
}

/// The credential a request carries as is. A signature is not one.
pub(crate) fn exposed(auth: &UpstreamAuth) -> Option<&Secret> {
    match auth {
        UpstreamAuth::Bearer(value) | UpstreamAuth::Header { value, .. } => Some(value),
        UpstreamAuth::Signed(_) => None,
    }
}

/// Adds a credential to a request that is otherwise complete.
pub(crate) fn authenticate(
    request: RequestBuilder,
    auth: &UpstreamAuth,
) -> Result<RequestBuilder, ProviderError> {
    let signer = match auth {
        UpstreamAuth::Bearer(token) => return Ok(request.header(AUTHORIZATION, bearer(token)?)),
        UpstreamAuth::Header { name, value } => {
            return Ok(request.header(name, sensitive(value)?));
        }
        UpstreamAuth::Signed(signer) => signer,
    };
    const BROKEN: ProviderError = ProviderError::Protocol("the request cannot be signed");
    let (client, request) = request.build_split();
    let mut request = request.map_err(|_| BROKEN)?;
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
        .collect();
    let body = request.body().and_then(reqwest::Body::as_bytes);
    let added = signer.sign(&OutgoingRequest {
        method: request.method().as_str(),
        url: request.url().as_str(),
        headers: &headers,
        body: body.unwrap_or_default(),
    });
    for (name, value) in added.map_err(|_| BROKEN)? {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| BROKEN)?;
        request.headers_mut().insert(name, sensitive(&value)?);
    }
    Ok(RequestBuilder::from_parts(client, request))
}

/// A header value that HTTP libraries keep out of their logs.
fn sensitive(value: &Secret) -> Result<HeaderValue, ProviderError> {
    let mut value =
        HeaderValue::from_str(value.expose()).map_err(|_| ProviderError::InvalidCredentials)?;
    value.set_sensitive(true);
    Ok(value)
}

pub(crate) fn bearer(token: &Secret) -> Result<HeaderValue, ProviderError> {
    sensitive(&Secret::new(format!("Bearer {}", token.expose())))
}

fn transport_error(error: &reqwest::Error) -> ProviderError {
    let mut source = Some(error as &(dyn StdError + 'static));
    while let Some(cause) = source {
        if cause.is::<ForbiddenAddress>() {
            return ProviderError::ForbiddenAddress;
        }
        source = cause.source();
    }
    if error.is_timeout() {
        ProviderError::Timeout
    } else {
        ProviderError::Unreachable
    }
}

async fn check(mut response: Response, secrets: &[&str]) -> Result<Response, ProviderError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status.is_redirection() {
        return Err(ProviderError::Protocol("the address redirects elsewhere"));
    }
    let header = |name: &str| {
        let value = response.headers().get(name)?.to_str().ok()?;
        Some(value.to_owned())
    };
    let retry_after = header(RETRY_AFTER.as_str())
        .and_then(|v| v.parse().ok())
        .map(Duration::from_secs);
    // "ThrottlingException:http://internal.amazon.com/..."
    let code = header("x-amzn-errortype");
    let code = code.as_deref().and_then(|v| v.split(':').next());
    let body = read_up_to(&mut response, MAX_ERROR_BYTES)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    Err(ProviderError::from_reply(
        status.as_u16(),
        code,
        retry_after,
        &body,
        secrets,
    ))
}

/// The whole body, or `None` when it is larger than `limit`.
async fn read_up_to(
    response: &mut Response,
    limit: usize,
) -> Result<Option<Vec<u8>>, ProviderError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| transport_error(&e))? {
        if body.len() + chunk.len() > limit {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

#[derive(Debug, thiserror::Error)]
#[error("forbidden address")]
struct ForbiddenAddress;

/// Resolves names and drops cloud metadata addresses. Checking the result of
/// the very lookup used to connect leaves no room for DNS rebinding.
struct GuardedResolver;

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if found.iter().any(|a| is_metadata_address(a.ip())) {
                return Err(ForbiddenAddress.into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Refuses a URL that names a cloud metadata service. Names are checked again
/// when they are resolved.
pub fn check_host(url: &Url) -> Result<(), ProviderError> {
    let forbidden = match url.host() {
        Some(Host::Ipv4(ip)) => is_metadata_address(ip.into()),
        Some(Host::Ipv6(ip)) => is_metadata_address(ip.into()),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            name == "metadata" || name.ends_with("metadata.google.internal")
        }
        None => true,
    };
    if forbidden {
        Err(ProviderError::ForbiddenAddress)
    } else {
        Ok(())
    }
}

/// Link-local and other addresses where clouds serve machine credentials.
/// Loopback and private networks stay allowed: that is where self-hosted
/// models run.
pub(crate) fn is_metadata_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_metadata_v4(ip),
        IpAddr::V6(ip) => {
            let embedded = embedded_v4(ip);
            ip.is_unspecified()
                || ip.is_multicast()
                || ip.segments()[0] & 0xffc0 == 0xfe80
                || ip == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254)
                || ip == Ipv6Addr::new(0xfd20, 0xce, 0, 0, 0, 0, 0, 0x254)
                || embedded.is_some_and(is_metadata_v4)
        }
    }
}

fn is_metadata_v4(ip: Ipv4Addr) -> bool {
    ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || [
            Ipv4Addr::new(100, 100, 100, 200), // Alibaba Cloud
            Ipv4Addr::new(168, 63, 129, 16),   // Azure
            Ipv4Addr::new(192, 0, 0, 192),     // Oracle Cloud
        ]
        .contains(&ip)
}

/// The IPv4 address inside a mapped, compatible, NAT64 or 6to4 address.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = ip.segments();
    let join = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match s {
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low] if ip != Ipv6Addr::LOCALHOST => {
            Some(join(high, low))
        }
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] => Some(join(high, low)),
        [0x2002, high, low, ..] => Some(join(high, low)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(url: &str) -> bool {
        check_host(&Url::parse(url).unwrap()).is_ok()
    }

    #[test]
    fn metadata_services_are_refused_in_every_notation() {
        for url in [
            "http://169.254.169.254/",
            "http://2852039166/",
            "http://0xa9fea9fe/",
            "http://0251.0376.0251.0376/",
            "http://169.254.43518/",
            "http://[::ffff:169.254.169.254]/",
            "http://[::169.254.169.254]/",
            "http://[64:ff9b::a9fe:a9fe]/",
            "http://[2002:a9fe:a9fe::]/",
            "http://[fe80::1]/",
            "http://[fd00:ec2::254]/",
            "http://[fd20:ce::254]/",
            "http://100.100.100.200/",
            "http://168.63.129.16/",
            "http://192.0.0.192/",
            "http://0.0.0.0/",
            "http://[::]/",
            "http://metadata/",
            "http://metadata.google.internal/",
            "http://METADATA.google.internal./",
        ] {
            assert!(!allowed(url), "{url}");
        }
    }

    #[test]
    fn local_servers_are_allowed() {
        for url in [
            "http://127.0.0.1:11434/v1",
            "http://localhost:1234/v1",
            "http://[::1]:8000/v1",
            "http://192.168.1.20:8000/v1",
            "http://10.0.0.5/v1",
            "http://[fd12:3456::1]/v1",
            "https://models.example.com/v1",
        ] {
            assert!(allowed(url), "{url}");
        }
    }

    #[tokio::test]
    async fn names_are_checked_when_they_are_resolved() {
        let resolve = |name: &str| GuardedResolver.resolve(name.parse().unwrap());
        assert!(resolve("localhost").await.is_ok());
        // Stands for any name whose record points there.
        let error = resolve("169.254.169.254").await.err().unwrap();
        assert!(error.is::<ForbiddenAddress>());
    }

    #[tokio::test]
    async fn one_renewal_serves_concurrent_callers() {
        let client = Client::new(Timeouts::default()).unwrap();
        let renewals = Mutex::new(0);
        let get = |id: &'static str, life: u64| {
            let (client, renewals) = (&client, &renewals);
            async move {
                let renew = || async move {
                    tokio::task::yield_now().await;
                    *renewals.lock().unwrap() += 1;
                    Ok(AccessToken {
                        value: Secret::new(format!("token {id}")),
                        expires: Instant::now() + Duration::from_secs(life),
                    })
                };
                let token = client.token(&["kind", id], renew).await.unwrap();
                assert_eq!(token.expose(), format!("token {id}"));
            }
        };
        let count = || *renewals.lock().unwrap();

        futures_util::future::join_all((0..8).map(|_| get("a", 3600))).await;
        assert_eq!(count(), 1);
        get("b", 60).await; // nearly expired: never reused
        get("b", 3600).await;
        assert_eq!(count(), 3);
        client.forget_token(&["kind", "a"]);
        get("a", 3600).await;
        assert_eq!(count(), 4);
    }
}
