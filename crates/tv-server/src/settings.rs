//! Settings imposed by the environment or by a configuration file. They win
//! over the administration pages, which show them as locked.

use ipnet::IpNet;
use serde::{Deserialize, Deserializer, Serializer};
pub use tv_core::Secret;

pub use crate::auth::directory::LdapSettings;
pub use crate::auth::oidc::OidcSettings;

/// Administrator created at the first start, for automated deployments. Has no
/// effect once an administrator exists.
#[derive(Debug, Clone)]
pub struct FirstAdmin {
    pub username: String,
    pub password: Secret,
}

/// `None` leaves the setting to the administration pages.
#[derive(Debug, Clone, Default)]
pub struct ImposedSettings {
    /// Address used by the employees, such as `https://veil.example.com`.
    pub public_url: Option<String>,
    /// Reverse proxies whose `X-Forwarded-*` headers are believed. By default,
    /// this machine and, in a container, the containers beside it.
    pub trusted_proxies: Option<Vec<IpNet>>,
    pub first_admin: Option<FirstAdmin>,
    /// A company connection, as the JSON document that
    /// `tv_providers::Account::from_json` reads. It may also hold `name`,
    /// `allowed_models` and `groups`.
    pub company_connection: Option<Secret>,
    /// Providers for which every employee may use a personal account. An empty
    /// list turns personal accounts off for good.
    pub personal_accounts: Option<Vec<String>>,
    /// Directory of the employees. Local accounts keep working.
    pub ldap: Option<LdapSettings>,
    /// Single sign-on. Local accounts keep working.
    pub oidc: Option<OidcSettings>,
}

/// Writes a secret in clear in a settings document, which is encrypted as a
/// whole. Serialising a [`Secret`] directly would only keep its mask.
pub mod stored_secret {
    use super::*;

    pub fn serialize<S: Serializer>(secret: &Option<Secret>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(secret.as_ref().map_or("", Secret::expose))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Secret>, D::Error> {
        let text = String::deserialize(from)?;
        Ok((!text.is_empty()).then(|| Secret::new(text)))
    }
}
