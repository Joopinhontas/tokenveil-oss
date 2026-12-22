//! Connectors: remote servers of the Model Context Protocol that an
//! administrator added, and that a user lets a conversation use.
//!
//! Such a server is a stranger. What it describes is reviewed, what it
//! receives is shown, what it answers is masked: see [`crate::reply`] and
//! `docs/connectors.md`.

pub mod address;
pub mod definition;
pub mod link;
pub mod mcp;
pub mod oauth;
pub mod offered;
pub mod ready;

use serde::{Deserialize, Serialize};
use url::Url;

use address::Inside;

/// How a server knows who asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    /// Each user signs in with their own account.
    #[serde(rename = "oauth")]
    Account,
    /// One key, given by the administrator.
    Key,
    None,
}

impl Auth {
    pub fn id(self) -> &'static str {
        match self {
            Self::Account => "oauth",
            Self::Key => "key",
            Self::None => "none",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        [Self::Account, Self::Key, Self::None]
            .into_iter()
            .find(|auth| auth.id() == id)
    }
}

/// A server that an administrator added.
#[derive(Debug, Clone)]
pub struct Server {
    pub id: i64,
    pub name: String,
    pub url: Url,
    pub auth: Auth,
    pub enabled: bool,
    /// It receives real values in place of tokens. Never a credential.
    pub real_values: bool,
    /// Exact hosts of the company network that it may lead to.
    pub private_hosts: Vec<String>,
}

impl Server {
    pub fn inside(&self) -> Inside {
        Inside::new(&self.private_hosts)
    }

    pub fn host(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        match self.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        }
    }
}

/// Why a connector gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Not encrypted, or inside the network.
    Address,
    Unreachable,
    Timeout,
    TooLarge,
    Redirected,
    Refused,
    Busy,
    Unexpected,
    /// No version of the protocol in common.
    Version,
    /// The account is missing, or no longer accepted.
    SignIn,
    /// The account may not do this.
    Forbidden,
    /// The server wants something that only a person could give.
    AsksMore,
    SessionOver,
    /// The tool is not the one that was reviewed.
    ToolChanged,
    /// Closed, or cut, since the question was asked.
    Closed,
    /// The sign-in service is not the one of the first time.
    Issuer,
    /// The sign-in service lacks what protects the sign-in.
    Unsafe,
    /// The sign-in service does not accept new applications by itself.
    Registration,
}

impl Trouble {
    pub fn code(self) -> &'static str {
        match self {
            Self::Address => "connector_address",
            Self::Unreachable => "connector_unreachable",
            Self::Timeout => "connector_timeout",
            Self::TooLarge => "connector_too_large",
            Self::Redirected => "connector_redirected",
            Self::Refused => "connector_refused",
            Self::Busy => "connector_busy",
            Self::Unexpected | Self::SessionOver => "connector_unexpected",
            Self::Version => "connector_version",
            Self::SignIn => "connector_sign_in",
            Self::Forbidden => "connector_forbidden",
            Self::AsksMore => "connector_asks_more",
            Self::ToolChanged => "connector_tool_changed",
            Self::Closed => "connector_closed",
            Self::Issuer => "connector_issuer",
            Self::Unsafe => "connector_unsafe",
            Self::Registration => "connector_registration",
        }
    }

    /// For the model and for the administrator: nothing in it comes from the
    /// server.
    pub fn explained(self) -> &'static str {
        match self {
            Self::Address => {
                "The address is not encrypted, or leads inside the company network. An \
                 administrator can allow this exact host."
            }
            Self::Unreachable => "The service cannot be reached.",
            Self::Timeout => "The service took too long to answer.",
            Self::TooLarge => "The answer of the service is too large.",
            Self::Redirected => "The service redirects to another address, which is not followed.",
            Self::Refused => "The service refused the request.",
            Self::Busy => "The service receives too many requests. Try again later.",
            Self::Unexpected | Self::SessionOver => {
                "The answer is not the one of a Model Context Protocol server."
            }
            Self::Version => "The service speaks no version of the protocol that is known here.",
            Self::SignIn => "The user has to connect their account again, in their settings.",
            Self::Forbidden => "The account of the user may not do this.",
            Self::AsksMore => "The service asks for more than this application can give it.",
            Self::ToolChanged => {
                "The service changed this tool. An administrator has to review it first."
            }
            Self::Closed => "This tool is closed.",
            Self::Issuer => {
                "The service now sends people to another sign-in service. An administrator has \
                 to check it."
            }
            Self::Unsafe => "The sign-in service lacks a protection that is required here.",
            Self::Registration => {
                "The sign-in service wants this application to be registered by hand. An \
                 administrator has to give its client ID."
            }
        }
    }
}
