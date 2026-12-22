//! Link with the AI providers.

use futures_util::future::join_all;
use serde::Serialize;
use tv_providers::{
    newest_per_family, Account, Client, Model, Owner, Provider, ProviderError, ProviderKind,
};

use crate::access::{model_allowed, Accounts, Chosen, Source, Wanted};
use crate::error::{ApiError, ApiResult};
use crate::settings::Secret;
use crate::state::ServerState;
use crate::store::{CompanyConnection, ContractState, Store, User, PERSONAL};
use crate::tools::Policy;

/// Opens AI accounts. Implemented by the real HTTP client, and by tests.
pub trait Connector: Send + Sync {
    fn connect(&self, account: &Account, owner: Owner) -> Result<Box<dyn Provider>, ProviderError>;
}

impl Connector for Client {
    fn connect(&self, account: &Account, owner: Owner) -> Result<Box<dyn Provider>, ProviderError> {
        account.connect(self, owner)
    }
}

impl Contract {
    /// Name of the company connection, if it is one.
    pub fn company(&self) -> Option<&str> {
        (self.source == Source::Company).then_some(self.connection_name.as_str())
    }
}

/// The account and the model that answer one request.
pub struct Contract {
    pub provider: Box<dyn Provider>,
    pub provider_id: String,
    pub model: String,
    pub source: Source,
    /// [`PERSONAL`] for the user's own account.
    pub connection_id: i64,
    pub connection_name: String,
}

#[derive(Serialize)]
pub struct CatalogEntry {
    provider: &'static str,
    provider_label: &'static str,
    source: Source,
    /// Which company connection, when there are several.
    connection_id: Option<i64>,
    connection: Option<String>,
    /// Why the list may be out of date.
    problem: Option<String>,
    /// Stable identifier of `problem`.
    problem_code: Option<&'static str>,
    models: Vec<CatalogModel>,
}

#[derive(Serialize)]
struct CatalogModel {
    id: String,
    label: String,
    source: Source,
    /// Whether the model can use tools, as far as this server knows.
    tools: bool,
    /// It can search the web here: by itself under the company contract, or
    /// through the search server of the company.
    web: bool,
}

pub fn company_cache_key(id: i64) -> String {
    format!("company/{id}")
}

pub fn personal_cache_key(username: &str, provider: &str) -> String {
    format!("personal/{}/{provider}", username.to_ascii_lowercase())
}

/// The provider of an account, by its identifier in the API.
pub fn kind(id: &str) -> Option<ProviderKind> {
    ProviderKind::ALL.into_iter().find(|kind| kind.id() == id)
}

impl ServerState {
    /// Opens the account chosen for a request.
    pub(crate) async fn contract(
        &self,
        user: &User,
        wanted: &Wanted,
        last: Option<(String, i64)>,
    ) -> ApiResult<Contract> {
        let accounts = self.accounts(user).await?;
        let last = last.as_ref().map(|(provider, id)| (provider.as_str(), *id));
        let chosen = accounts.choose(wanted, last)?;
        let provider = self.open_account(user, &chosen).await?;
        let model = wanted.model.clone().filter(|model| !model.is_empty());
        Ok(match chosen {
            Chosen::Company(connection) => {
                let model = match model {
                    Some(model) if model_allowed(&connection, &model) => model,
                    Some(_) => {
                        return Err(ApiError::forbidden(
                            "model_not_allowed",
                            "This model is not allowed on the company connection.",
                        ))
                    }
                    None => {
                        let key = company_cache_key(connection.id);
                        self.first_model(&key, provider.as_ref(), Some(&connection))
                            .await?
                    }
                };
                Contract {
                    provider,
                    provider_id: connection.provider,
                    model,
                    source: Source::Company,
                    connection_id: connection.id,
                    connection_name: connection.name,
                }
            }
            Chosen::Personal(provider_id) => {
                let model = match model {
                    Some(model) => model,
                    None => {
                        let key = personal_cache_key(&user.username, &provider_id);
                        self.first_model(&key, provider.as_ref(), None).await?
                    }
                };
                Contract {
                    provider,
                    provider_id,
                    model,
                    source: Source::Personal,
                    connection_id: PERSONAL,
                    connection_name: "personal".into(),
                }
            }
        })
    }

    async fn open_account(&self, user: &User, chosen: &Chosen) -> ApiResult<Box<dyn Provider>> {
        let (id, username) = (chosen.clone(), user.username.clone());
        let credentials = self
            .run(move |store| match id {
                Chosen::Company(connection) => store.connection_credentials(connection.id),
                Chosen::Personal(provider) => store.personal_credentials(&username, &provider),
            })
            .await?
            .ok_or_else(ApiError::not_found)?;
        let owner = match chosen {
            Chosen::Company(_) => Owner::Company,
            Chosen::Personal(_) => Owner::Person,
        };
        self.connect(&credentials, owner)
            .map_err(|error| ApiError::bad_gateway(error.code(), error.to_string()))
    }

    pub(crate) fn connect(
        &self,
        credentials: &Secret,
        owner: Owner,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        let account = Account::from_json(credentials.expose())?;
        self.connector().connect(&account, owner)
    }

    async fn first_model(
        &self,
        key: &str,
        provider: &dyn Provider,
        connection: Option<&CompanyConnection>,
    ) -> ApiResult<String> {
        let (models, problem) = self.models_of(key, provider, connection, false).await;
        if let Some(model) = models.into_iter().next() {
            return Ok(model.id);
        }
        Err(match (problem, connection) {
            (Some(problem), connection) => {
                let company = connection.map(|connection| connection.name.as_str());
                explain(&problem, company)
            }
            (None, _) => ApiError::bad_request("no_model", "Choose a model."),
        })
    }

    async fn models_of(
        &self,
        key: &str,
        provider: &dyn Provider,
        connection: Option<&CompanyConnection>,
        all: bool,
    ) -> (Vec<Model>, Option<ProviderError>) {
        let list = self.model_cache().get(key, provider).await;
        if let (Some(connection), Some(problem)) = (connection, &list.problem) {
            self.note_contract(connection.id, Err(problem)).await;
        }
        let Some(connection) = connection.filter(|c| !c.allowed_models.is_empty()) else {
            let models = if all {
                list.models
            } else {
                newest_per_family(&list.models)
            };
            return (models, list.problem);
        };
        // The administrator's list wins, even for a model that the provider
        // does not list.
        let models = connection
            .allowed_models
            .iter()
            .map(|id| {
                let known = list.models.iter().find(|model| model.id == *id);
                known.cloned().unwrap_or_else(|| Model {
                    id: id.clone(),
                    label: id.clone(),
                })
            })
            .collect();
        (models, list.problem)
    }

    /// Models within reach of a user, per account. `all` adds older versions.
    pub(crate) async fn catalog(&self, user: &User, all: bool) -> ApiResult<Vec<CatalogEntry>> {
        let accounts: Accounts = self.accounts(user).await?;
        let tools = self.run(Store::tool_policy).await?;
        let company = accounts.company().cloned().map(Chosen::Company);
        let personal = accounts
            .personal()
            .map(|provider| Chosen::Personal(provider.to_owned()));
        let entries = company
            .chain(personal)
            .map(|chosen| self.catalog_entry(user, chosen, all, &tools));
        Ok(join_all(entries).await.into_iter().flatten().collect())
    }

    async fn catalog_entry(
        &self,
        user: &User,
        chosen: Chosen,
        all: bool,
        policy: &Policy,
    ) -> Option<CatalogEntry> {
        let (provider_id, source) = match &chosen {
            Chosen::Company(connection) => (connection.provider.as_str(), Source::Company),
            Chosen::Personal(provider) => (provider.as_str(), Source::Personal),
        };
        let kind = kind(provider_id)?;
        let connection = match &chosen {
            Chosen::Company(connection) => Some(connection),
            Chosen::Personal(_) => None,
        };
        let key = connection.map_or_else(
            || personal_cache_key(&user.username, provider_id),
            |connection| company_cache_key(connection.id),
        );
        let (models, problem) = match self.open_account(user, &chosen).await {
            Ok(provider) => {
                let (models, problem) = self
                    .models_of(&key, provider.as_ref(), connection, all)
                    .await;
                (models, problem.map(|p| (p.code(), p.to_string())))
            }
            Err(error) => (Vec::new(), Some((error.code(), error.to_string()))),
        };
        let company = source == Source::Company;
        let web = policy.searches(kind, company);
        let models = models
            .into_iter()
            .map(|model| {
                let tools = kind.uses_tools() && !self.is_without_tools(provider_id, &model.id);
                CatalogModel {
                    tools,
                    web: tools && web,
                    id: model.id,
                    label: model.label,
                    source,
                }
            })
            .collect();
        Some(CatalogEntry {
            provider: kind.id(),
            provider_label: kind.label(),
            source,
            connection_id: connection.map(|connection| connection.id),
            connection: connection.map(|connection| connection.name.clone()),
            problem_code: problem.as_ref().map(|problem| problem.0),
            problem: problem.map(|problem| problem.1),
            models,
        })
    }

    /// Remembers what an answer says about a company contract.
    pub(crate) async fn note_contract(&self, id: i64, result: Result<(), &ProviderError>) {
        if id == PERSONAL {
            return;
        }
        let (state, detail) = match result {
            Ok(()) => (ContractState::Ok, String::new()),
            Err(error) => {
                let state = match error {
                    ProviderError::InvalidCredentials => ContractState::Revoked,
                    ProviderError::NoCredit => ContractState::Exhausted,
                    ProviderError::Unreachable => ContractState::Unreachable,
                    // Says nothing about the contract itself.
                    _ => return,
                };
                (state, error.to_string())
            }
        };
        let noted = self
            .run(move |store| store.note_contract_state(id, state, &detail))
            .await;
        if let Err(error) = noted {
            tracing::warn!(%error, "the state of a connection was not saved");
        }
    }
}

/// What the user reads when the provider fails. Nothing here comes from a
/// message: at worst, the provider quotes masked text. `company` names the
/// company connection, if that is what failed.
pub fn explain(error: &ProviderError, company: Option<&str>) -> ApiError {
    let text = match (company, error) {
        (
            Some(name),
            ProviderError::InvalidCredentials
            | ProviderError::NoCredit
            | ProviderError::PermissionDenied,
        ) => format!(
            "The company connection \"{name}\" does not work: {error}. Tell your administrator."
        ),
        _ => format!("The AI provider did not answer: {error}."),
    };
    match error {
        ProviderError::RateLimited { retry_after } => {
            let seconds = retry_after.map_or(60, |wait| wait.as_secs().max(1));
            ApiError::rate_limited(text, seconds)
        }
        ProviderError::TooLong | ProviderError::InvalidRequest(_) => {
            ApiError::bad_request(error.code(), text)
        }
        _ => ApiError::bad_gateway(error.code(), text),
    }
}
