//! What the gateway asks the server: whose key this is, which account pays,
//! what to mask, where to keep the mapping and the activity. Every answer is
//! read again from the database, so a change applies to the next request.

use std::collections::BTreeMap;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use serde::Serialize;
use tokio::runtime::Handle;
use tv_core::{
    Activity, ActivityLog, CompanyCredential, Credential, CredentialRequest, DetectOptions, Engine,
    KeyVerifier, Refusal, Session, SessionError, SessionStore, StoreError, UpstreamAuth,
    UpstreamCredentials,
};
use tv_providers::{Account, Owner, Provider, ProviderKind};

use crate::access::{model_allowed, Accounts, Source};
use crate::state::ServerState;
use crate::store::{CompanyConnection, DbError, UsageRecord, PERSONAL};
use crate::veil::common_rules;

/// Providers whose API a family of clients understands.
fn serves(family: &str, provider: &str) -> bool {
    match family {
        "anthropic" => provider == ProviderKind::Claude.id(),
        "openai" => [
            ProviderKind::Openai,
            ProviderKind::Azure,
            ProviderKind::Local,
        ]
        .iter()
        .any(|kind| kind.id() == provider),
        _ => false,
    }
}

/// Provider of the personal accounts of a family.
fn personal_provider(family: &str) -> Option<&'static str> {
    match family {
        "anthropic" => Some(ProviderKind::Claude.id()),
        "openai" => Some(ProviderKind::Openai.id()),
        _ => None,
    }
}

/// Longest wait for a short-lived credential. The provider layer keeps them, so
/// most requests do not wait at all.
const RENEWAL: Duration = Duration::from_secs(20);

/// Asks the provider layer for a credential, from a thread that may block.
fn upstream_auth(provider: Box<dyn Provider>) -> Result<UpstreamAuth, Refusal> {
    let unavailable = |reason: &str| Refusal::ConnectionUnavailable(reason.into());
    let runtime = Handle::try_current().map_err(|_| unavailable("the server is stopping"))?;
    let (sender, receiver) = mpsc::sync_channel(1);
    runtime.spawn(async move {
        // Nobody waits any more after the time limit.
        let _ = sender.send(provider.upstream_auth().await);
    });
    receiver
        .recv_timeout(RENEWAL)
        .map_err(|_| unavailable("the credential took too long to renew"))?
        .map_err(|error| unavailable(&error.to_string()))
}

/// The company connection that answers a client, the default one first.
fn company<'a>(
    accounts: &'a Accounts,
    family: &str,
    model: Option<&str>,
) -> Result<&'a CompanyConnection, Refusal> {
    let mine: Vec<_> = accounts
        .company()
        .filter(|connection| serves(family, &connection.provider))
        .collect();
    let Some(first) = mine.first() else {
        return Err(
            if accounts.exists(|connection| serves(family, &connection.provider)) {
                Refusal::NotAllowed
            } else {
                Refusal::NoConnection
            },
        );
    };
    match model {
        None => Ok(first),
        Some(model) => mine
            .iter()
            .find(|connection| model_allowed(connection, model))
            .copied()
            .ok_or(Refusal::ModelNotAllowed),
    }
}

fn personal(accounts: &Accounts, family: &str) -> Result<(), Refusal> {
    match personal_provider(family) {
        Some(provider) if accounts.personal_allowed(provider) => Ok(()),
        _ => Err(Refusal::PersonalAccountsOff),
    }
}

/// Accounts that a user may use with the coding agents, per family.
#[derive(Serialize)]
pub struct Modes {
    anthropic: Vec<Source>,
    openai: Vec<Source>,
    /// Name of the company connection in use, per family.
    connections: BTreeMap<&'static str, String>,
    /// Why a mode is missing: family, mode, reason.
    refused: BTreeMap<&'static str, BTreeMap<&'static str, Refusal>>,
}

type OpenConnection<'a> = (&'a CompanyConnection, Box<dyn Provider>);

impl ServerState {
    fn accounts_of(&self, username: &str) -> Result<Option<Accounts>, DbError> {
        let store = self.store();
        store
            .user(username)?
            .map(|user| Accounts::load(store, &user, self.imposed_personal()))
            .transpose()
    }

    /// The company connection that answers a client, ready to be asked for its
    /// credential.
    fn company_provider<'a>(
        &self,
        accounts: &'a Accounts,
        family: &str,
        model: Option<&str>,
    ) -> Result<Result<OpenConnection<'a>, Refusal>, DbError> {
        let connection = match company(accounts, family, model) {
            Ok(connection) => connection,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let Some(credentials) = self.store().connection_credentials(connection.id)? else {
            return Ok(Err(Refusal::NoConnection));
        };
        let provider = Account::from_json(credentials.expose())
            .and_then(|account| self.connector().connect(&account, Owner::Company));
        Ok(match provider {
            Ok(provider) => Ok((connection, provider)),
            Err(error) => Err(Refusal::ConnectionUnavailable(error.to_string())),
        })
    }

    fn company_credential(
        &self,
        accounts: &Accounts,
        family: &str,
        model: Option<&str>,
    ) -> Result<Result<CompanyCredential, Refusal>, DbError> {
        let (connection, provider) = match self.company_provider(accounts, family, model)? {
            Ok(found) => found,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // The public addresses are a setting of the gateway: a company can
        // choose the European one.
        let base_url = match provider.kind() {
            ProviderKind::Claude | ProviderKind::Openai => None,
            _ => provider.base_url().map(str::to_owned),
        };
        Ok(upstream_auth(provider).map(|auth| CompanyCredential {
            connection: connection.id.to_string(),
            base_url,
            auth,
        }))
    }

    /// What `GET /gateway/modes` answers: the same choice as for a request, without
    /// asking for a credential.
    pub(crate) fn gateway_modes(&self, username: &str) -> Result<Option<Modes>, DbError> {
        let Some(accounts) = self.accounts_of(username)? else {
            return Ok(None);
        };
        let mut connections = BTreeMap::new();
        let mut refused: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        let mut modes = |family: &'static str| -> Result<Vec<Source>, DbError> {
            let mut allowed = Vec::new();
            match self.company_provider(&accounts, family, None)? {
                Ok((connection, _)) => {
                    allowed.push(Source::Company);
                    connections.insert(family, connection.name.clone());
                }
                Err(refusal) => {
                    refused
                        .entry(family)
                        .or_default()
                        .insert("company", refusal);
                }
            }
            match personal(&accounts, family) {
                Ok(()) => allowed.push(Source::Personal),
                Err(refusal) => {
                    refused
                        .entry(family)
                        .or_default()
                        .insert("personal", refusal);
                }
            }
            Ok(allowed)
        };
        Ok(Some(Modes {
            anthropic: modes("anthropic")?,
            openai: modes("openai")?,
            connections,
            refused,
        }))
    }

    /// The detection engine with the regular expressions of the organisation,
    /// to use with [`Self::gateway_options`].
    pub fn gateway_engine(&self) -> Arc<dyn Engine> {
        self.shared_engine()
    }

    /// The passes of large analyses: the gateway takes its turns with the
    /// rest of the server.
    pub fn gateway_admission(&self) -> Arc<tv_core::Admission> {
        Arc::clone(self.admission())
    }

    /// What to mask for everyone: call it for each request. The terms that
    /// apply to a single user are not included.
    pub fn gateway_options(&self) -> Result<DetectOptions, StoreError> {
        Ok(common_rules(self.store())?.options.clone())
    }

    /// Counts the tokens of a gateway request. `family` and `connection` are
    /// those of the request and of [`CompanyCredential`]. Blocks on the disk.
    pub fn record_gateway_usage(
        &self,
        username: &str,
        family: &str,
        model: &str,
        connection: Option<&str>,
        (input_tokens, output_tokens): (u64, u64),
    ) -> Result<(), StoreError> {
        let store = self.store();
        let id = connection.and_then(|id| id.parse().ok());
        let found = match id {
            Some(id) => store.connections()?.into_iter().find(|c| c.id == id),
            None => None,
        };
        let removed = connection.map_or("personal", |_| "removed connection");
        store.record_usage(&UsageRecord {
            username,
            connection_id: id.unwrap_or(PERSONAL),
            connection_name: found.as_ref().map_or(removed, |c| c.name.as_str()),
            provider: found.as_ref().map_or_else(
                || personal_provider(family).unwrap_or(family),
                |c| c.provider.as_str(),
            ),
            model,
            input_tokens,
            output_tokens,
        })?;
        Ok(())
    }
}

impl KeyVerifier for ServerState {
    fn verify(&self, key: &str) -> Result<Option<String>, StoreError> {
        self.store().verify(key)
    }
}

impl SessionStore for ServerState {
    fn update(
        &self,
        id: &str,
        change: &mut dyn FnMut(&mut Session) -> Result<(), SessionError>,
    ) -> Result<(), StoreError> {
        self.store().update(id, change)
    }

    fn snapshot(&self, id: &str) -> Result<Option<Session>, StoreError> {
        self.store().snapshot(id)
    }
}

impl ActivityLog for ServerState {
    fn record(&self, activity: Activity) -> Result<(), StoreError> {
        self.store().record(activity)
    }
}

impl UpstreamCredentials for ServerState {
    /// A client that sends its own credential asks for the personal account.
    /// Any other request is for the company: an account stored for the chat
    /// never replaces a missing connection by itself.
    fn resolve(&self, request: &CredentialRequest<'_>) -> Result<Credential, StoreError> {
        let Some(accounts) = self.accounts_of(request.user)? else {
            return Ok(Credential::Refused(Refusal::NotAllowed));
        };
        if request.client_sent_own {
            return Ok(match personal(&accounts, request.provider) {
                Ok(()) => Credential::Personal(None),
                Err(refusal) => Credential::Refused(refusal),
            });
        }
        let answer = self.company_credential(&accounts, request.provider, request.model)?;
        Ok(answer.map_or_else(Credential::Refused, Credential::Company))
    }
}
