use std::fmt;

use serde::Deserialize;
use url::{Host, Url};

use crate::{Client, Error};

/// Carries the employee's key when `Authorization` holds their own provider credential.
pub const KEY_HEADER: &str = "X-TokenVeil-Key";

/// Who pays for the model calls, and so which credential the client sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The company contract. The client only knows the employee's TokenVeil key.
    Company,
    /// The employee's own provider account, through the company gateway.
    Personal,
    /// `tokenveil gateway` on the same machine, with the developer's own account. No key.
    Local,
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Company => "company",
            Self::Personal => "personal",
            Self::Local => "local",
        })
    }
}

/// An employee's TokenVeil key. `Debug` never shows it.
#[derive(Clone)]
pub struct Key(String);

impl Key {
    pub fn new(key: &str) -> Result<Self, Error> {
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Error::InvalidKey);
        }
        Ok(Self(key.to_owned()))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(hidden)")
    }
}

/// How a client reaches the gateway.
#[derive(Debug, Clone)]
pub struct Connection {
    gateway: String,
    pub(crate) mode: Mode,
    pub(crate) key: Option<Key>,
}

impl Connection {
    /// `gateway` is the root of the gateway: `http://127.0.0.1:8610`, or
    /// `https://tokenveil.example.com/gateway` for a company server.
    pub fn new(gateway: &str, mode: Mode, key: Option<Key>) -> Result<Self, Error> {
        let url = Url::parse(gateway).map_err(|_| Error::Address("not a URL"))?;
        let loopback = match url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            None => return Err(Error::Address("no host name")),
        };
        match url.scheme() {
            "https" => {}
            "http" if loopback => {}
            "http" => {
                return Err(Error::Address(
                    "plain HTTP is only accepted on this machine, use https",
                ))
            }
            _ => return Err(Error::Address("use https")),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(Error::Address("it must not contain a credential"));
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(Error::Address("it must not contain `?` or `#`"));
        }
        if mode != Mode::Local && key.is_none() {
            return Err(Error::MissingKey);
        }
        Ok(Self {
            gateway: url.as_str().trim_end_matches('/').to_owned(),
            mode,
            key: key.filter(|_| mode != Mode::Local),
        })
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.gateway)
    }
}

/// The modes the server allows for the holder of a key, per provider.
///
/// ```
/// let offer: tv_clients::Offer = serde_json::from_str(
///     r#"{"anthropic": ["company", "personal"], "openai": ["company"]}"#,
/// ).unwrap();
/// assert_eq!(offer.modes(tv_clients::Client::Codex), [tv_clients::Mode::Company]);
/// ```
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Offer {
    #[serde(default)]
    anthropic: Vec<Mode>,
    #[serde(default)]
    openai: Vec<Mode>,
}

impl Offer {
    pub fn modes(&self, client: Client) -> &[Mode] {
        match client {
            Client::ClaudeCode => &self.anthropic,
            Client::Codex => &self.openai,
        }
    }

    /// The requested mode if it is allowed. Without a request, the company contract comes first.
    pub fn choose(&self, client: Client, requested: Option<Mode>) -> Result<Mode, Error> {
        let modes = self.modes(client);
        match requested {
            Some(mode) if modes.contains(&mode) => Ok(mode),
            Some(mode) => Err(Error::ModeNotAllowed { client, mode }),
            None if modes.contains(&Mode::Company) => Ok(Mode::Company),
            None => modes
                .first()
                .copied()
                .ok_or(Error::NoModeAllowed { client }),
        }
    }
}
