//! Port through which the gateway learns which upstream credential to use.
//!
//! The server implements it from the company connections and the personal
//! account policy. The gateway never decides on its own: a company
//! credential reaches the provider, never a workstation, and a personal
//! credential is only used where an administrator allowed it.

use std::fmt;
use std::sync::Arc;

use serde::{Serialize, Serializer};

use crate::StoreError;

/// A credential value. `Debug` and serialisation print a fixed mask, and
/// there is no `Display`: the only way to read it is [`Secret::expose`].
#[derive(Clone)]
pub struct Secret(String);

const MASK: &str = "[secret]";

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The real value, to put in an outgoing header and nowhere else.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASK)
    }
}

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(MASK)
    }
}

/// What the gateway is about to send, for the credentials that sign it.
#[derive(Clone, Copy)]
pub struct OutgoingRequest<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

impl fmt::Debug for OutgoingRequest<'_> {
    // The body is user content and the URL may carry a key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutgoingRequest")
            .field("method", &self.method)
            .field("headers", &self.headers.len())
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

/// Signs a request with a key that stays on the server side (AWS Signature
/// Version 4 for Bedrock, for example).
pub trait RequestSigner: Send + Sync {
    /// Headers to add to the request, replacing any header of the same name.
    /// The request must then be sent unchanged.
    fn sign(&self, request: &OutgoingRequest<'_>) -> Result<Vec<(String, Secret)>, StoreError>;
}

/// How a credential is attached to the upstream request.
#[derive(Clone)]
pub enum UpstreamAuth {
    /// `Authorization: Bearer <token>`. Also covers short-lived tokens that
    /// the server mints from a service identity (Vertex, Azure).
    Bearer(Secret),
    /// A key in a header of its own, such as `x-api-key` or `api-key`.
    Header { name: String, value: Secret },
    /// The request is signed once its final bytes are known.
    Signed(Arc<dyn RequestSigner>),
}

impl fmt::Debug for UpstreamAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bearer(_) => f.write_str("Bearer([secret])"),
            Self::Header { name, .. } => write!(f, "Header({name}: [secret])"),
            Self::Signed(_) => f.write_str("Signed"),
        }
    }
}

/// The question: which credential for this user, provider and model?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CredentialRequest<'a> {
    /// User name returned by [`crate::KeyVerifier`].
    pub user: &'a str,
    /// Provider family of the route: `anthropic`, `openai`, and so on.
    pub provider: &'a str,
    /// Model named in the request, when there is one.
    pub model: Option<&'a str>,
    /// Whether the client sent a provider credential of its own.
    pub client_sent_own: bool,
}

/// A company connection chosen for the request.
#[derive(Debug, Clone)]
pub struct CompanyCredential {
    /// Identifier of the connection, for usage accounting and activity.
    pub connection: String,
    /// Endpoint of the connection when it is not the provider's public one
    /// (Azure resource, OpenAI-compatible server).
    pub base_url: Option<String>,
    pub auth: UpstreamAuth,
}

/// Why no credential applies. The message shown to the user comes from
/// `Display` and never contains a credential.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum Refusal {
    #[error("no company connection is set up for this provider")]
    NoConnection,
    #[error("your account may not use the company connection for this provider")]
    NotAllowed,
    #[error("personal accounts are turned off for this provider")]
    PersonalAccountsOff,
    #[error("this model is not allowed on the company connection")]
    ModelNotAllowed,
    /// The contract is revoked, exhausted or failing its health check.
    #[error("the company connection is unavailable: {0}")]
    ConnectionUnavailable(String),
    #[error("{0}")]
    Other(String),
}

/// The answer. There is no fallback from one case to another: the gateway
/// does exactly what the answer says, or blocks.
#[derive(Debug, Clone)]
pub enum Credential {
    /// Remove whatever the client sent and attach the company credential.
    Company(CompanyCredential),
    /// The user's own account. `None`: forward the credential the client
    /// sent, unchanged. `Some`: attach the personal credential the server
    /// stores for this user.
    Personal(Option<UpstreamAuth>),
    /// Block the request and show the reason.
    Refused(Refusal),
}

/// Decides which upstream credential applies to a request.
pub trait UpstreamCredentials: Send + Sync {
    /// Called for every request, so that a change of policy applies at once
    /// to running sessions. An error blocks the request.
    fn resolve(&self, request: &CredentialRequest<'_>) -> Result<Credential, StoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake() -> String {
        ["zx", "81", "qq", "LK", "07"].concat()
    }

    #[test]
    fn a_secret_never_prints() {
        let value = fake();
        let auths = [
            UpstreamAuth::Bearer(Secret::new(value.clone())),
            UpstreamAuth::Header {
                name: "x-api-key".to_owned(),
                value: Secret::new(value.clone()),
            },
        ];
        for auth in auths {
            let company = Credential::Company(CompanyCredential {
                connection: "main".to_owned(),
                base_url: None,
                auth: auth.clone(),
            });
            let personal = Credential::Personal(Some(auth));
            for printed in [format!("{company:?}"), format!("{personal:#?}")] {
                assert!(!printed.contains(&value), "{printed}");
            }
        }
        let secret = Secret::new(value.clone());
        assert_eq!(serde_json::to_string(&secret).unwrap(), "\"[secret]\"");
        assert_eq!(secret.expose(), value);
    }

    #[test]
    fn a_signer_sees_the_request_and_debug_hides_it() {
        struct Fixed;
        impl RequestSigner for Fixed {
            fn sign(&self, r: &OutgoingRequest<'_>) -> Result<Vec<(String, Secret)>, StoreError> {
                Ok(vec![(
                    "authorization".to_owned(),
                    Secret::new(format!("sig {} {}", r.method, r.body.len())),
                )])
            }
        }
        let request = OutgoingRequest {
            method: "POST",
            url: "https://example.invalid/model?key=abc",
            headers: &[],
            body: b"private text",
        };
        let UpstreamAuth::Signed(signer) = UpstreamAuth::Signed(Arc::new(Fixed)) else {
            unreachable!()
        };
        let headers = signer.sign(&request).unwrap();
        assert_eq!(headers[0].1.expose(), "sig POST 12");
        let printed = format!("{request:?} {headers:?}");
        assert!(!printed.contains("private") && !printed.contains("key=abc"));
        assert!(!printed.contains("sig POST"));
    }

    #[test]
    fn a_refusal_has_a_message_and_a_stable_code() {
        let refusal = Refusal::PersonalAccountsOff;
        assert_eq!(
            refusal.to_string(),
            "personal accounts are turned off for this provider"
        );
        assert_eq!(
            serde_json::to_string(&refusal).unwrap(),
            r#"{"code":"personal_accounts_off"}"#
        );
    }
}
