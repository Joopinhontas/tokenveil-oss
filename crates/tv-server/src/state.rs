//! Everything the routes share.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use ipnet::IpNet;
use serde::Deserialize;
use tv_core::{Admission, DetectOptions, Engine, EngineError};
use tv_docs::Worker;
use tv_providers::{Account, ModelCache};
use url::Url;

use crate::ai::Connector;
use crate::api::accounts::{credentials, personal_kinds};
use crate::attached::Attached;
use crate::auth::oidc::Sso;
use crate::auth::password;
use crate::auth::setup::SetupCode;
use crate::auth::throttle::Throttle;
use crate::auth::watch::Watch;
use crate::connectors::link::Links;
use crate::error::{ApiError, ApiResult};
use crate::live::Live;
use crate::memory::Looks;
use crate::origin::default_proxies;
use crate::projects::Ahead;
use crate::settings::{ImposedSettings, LdapSettings, OidcSettings, Secret};
use crate::store::{DbError, NewConnection, Store};
use crate::tools::python::Python;
use crate::turns::Turns;
use crate::veil::{PatternEngine, SpanCache};

const MAINTENANCE: Duration = Duration::from_secs(3600);
/// Fictitious text in which any working engine finds something.
const SAMPLE: &str = "Contact: alice.martin@example.com";

/// Files read at the same time. Each one may take a lot of memory.
const READERS: usize = 2;
/// Analyses of one user at the same time: a message does not wait for the
/// knowledge that is read ahead.
const ANALYSES_PER_USER: usize = 2;

/// Analyses at the same time for the whole server. They only compute, so more
/// than there are processors would slow everybody down.
fn analyses() -> usize {
    let processors = std::thread::available_parallelism().map_or(1, usize::from);
    processors.max(2 * ANALYSES_PER_USER)
}

/// What the server needs to start.
pub struct ServerOptions {
    pub data_dir: PathBuf,
    /// Master key kept outside the data directory. `None` generates one inside.
    pub key_file: Option<PathBuf>,
    pub engine: Arc<dyn Engine>,
    /// Usually a [`tv_providers::Client`].
    pub connector: Arc<dyn Connector>,
    /// The binary terminates TLS itself.
    pub serves_https: bool,
    /// Process that reads the files of the users: a program that calls
    /// [`crate::run_worker`]. Without it, files are refused.
    pub reader: Option<Worker>,
    /// The Python that the browsers run. Without it, nobody can run code.
    pub python: Option<Python>,
    pub imposed: ImposedSettings,
    /// Turns of the large analyses, shared with the gateway of the process.
    pub admission: Arc<Admission>,
}

/// Reason why the server cannot start. Never contains a secret.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Store(#[from] DbError),
    #[error("{setting} is not valid: {reason}")]
    Setting {
        setting: &'static str,
        reason: String,
    },
}

/// Shared state of the server. Cheap to clone.
#[derive(Clone)]
pub struct ServerState(Arc<Shared>);

struct Shared {
    store: Store,
    engine: Arc<dyn Engine>,
    engine_works: AtomicBool,
    span_cache: SpanCache,
    connector: Arc<dyn Connector>,
    model_cache: ModelCache,
    imposed_personal: Option<Vec<String>>,
    imposed_ldap: Option<LdapSettings>,
    imposed_oidc: Option<OidcSettings>,
    sso: Sso,
    watch: Watch,
    serves_https: bool,
    reader: Option<Worker>,
    reading: Turns,
    preparing: Turns,
    analysing: Turns,
    admission: Arc<Admission>,
    ahead: Ahead,
    live: Live,
    python: Option<Python>,
    web_client: OnceLock<reqwest::Client>,
    links: Links,
    /// Models that refused a request with tools, until the next start.
    without_tools: Mutex<HashSet<(String, String)>>,
    /// Conversations that could not be read for the memory.
    looks: Looks,
    /// What was read from the files joined to messages.
    attached: Attached,
    public_url: Option<Url>,
    proxies: Vec<IpNet>,
    setup_code: SetupCode,
    limits: Limits,
}

pub struct Limits {
    pub login_per_account: Throttle,
    pub login_per_address: Throttle,
    pub setup_per_address: Throttle,
    /// Per key: evens out the peaks, the daily quota does the rest.
    pub api_calls: Throttle,
    /// Names without an account that a user typed to share a project.
    pub unknown_names: Throttle,
}

impl Default for Limits {
    fn default() -> Self {
        let quarter = Duration::from_secs(15 * 60);
        Self {
            login_per_account: Throttle::new(5, quarter),
            // Higher: a whole office can share one address.
            login_per_address: Throttle::new(20, quarter),
            setup_per_address: Throttle::new(10, quarter),
            api_calls: Throttle::new(30, Duration::from_secs(60)),
            unknown_names: Throttle::new(20, quarter),
        }
    }
}

impl ServerState {
    /// Opens the data directory, and creates or upgrades what is needed.
    pub fn open(options: ServerOptions) -> Result<Self, StartError> {
        let store = Store::open(&options.data_dir, options.key_file.as_deref())?;
        if let Some(admin) = &options.imposed.first_admin {
            if !store.has_admin()? {
                let invalid = |error: ApiError| StartError::Setting {
                    setting: "first administrator",
                    reason: error.to_string(),
                };
                crate::auth::check_new_username(&admin.username).map_err(invalid)?;
                password::check_new(admin.password.expose()).map_err(invalid)?;
                let hash = password::hash_now(admin.password.expose()).map_err(DbError::Crypto)?;
                if !store.create_first_admin(&admin.username, &hash)? {
                    return Err(StartError::Setting {
                        setting: "first administrator",
                        reason: "this name belongs to an account without administrator rights"
                            .into(),
                    });
                }
            }
        }
        impose_connection(&store, options.imposed.company_connection.as_ref())?;
        let setup_code = if store.has_admin()? {
            SetupCode::default()
        } else {
            SetupCode::generate().map_err(DbError::Crypto)?
        };
        Self::new(store, options, setup_code)
    }

    /// Opens an existing instance to run [`Self::health`] beside a running
    /// server. Nothing is created, changed or upgraded.
    pub fn inspect(options: ServerOptions) -> Result<Self, StartError> {
        let store = Store::inspect(&options.data_dir, options.key_file.as_deref())?;
        Self::new(store, options, SetupCode::default())
    }

    fn new(
        store: Store,
        options: ServerOptions,
        setup_code: SetupCode,
    ) -> Result<Self, StartError> {
        for provider in options.imposed.personal_accounts.iter().flatten() {
            if !personal_kinds().any(|kind| kind.id() == provider) {
                return Err(StartError::Setting {
                    setting: "personal accounts",
                    reason: format!("{provider} is not a provider of personal accounts"),
                });
            }
        }
        let public_url = options
            .imposed
            .public_url
            .map(|text| parse_public_url(&text))
            .transpose()?;
        store.trust_directory(&match &options.imposed.ldap {
            Some(imposed) => imposed.clone(),
            None => store.ldap_settings()?,
        });
        store.trust_sso(&match &options.imposed.oidc {
            Some(imposed) => imposed.clone(),
            None => store.oidc()?.settings,
        });
        Ok(Self(Arc::new(Shared {
            store,
            engine: Arc::new(PatternEngine::new(options.engine)),
            engine_works: AtomicBool::new(false),
            span_cache: SpanCache::default(),
            connector: options.connector,
            model_cache: ModelCache::default(),
            imposed_personal: options.imposed.personal_accounts,
            imposed_ldap: options.imposed.ldap,
            imposed_oidc: options.imposed.oidc,
            sso: Sso::default(),
            watch: Watch::default(),
            serves_https: options.serves_https,
            reader: options.reader,
            reading: Turns::new(READERS, 1),
            // Only the places of the users matter here.
            preparing: Turns::new(1, 1),
            analysing: Turns::new(analyses(), ANALYSES_PER_USER),
            admission: options.admission,
            ahead: Ahead::default(),
            live: Live::default(),
            python: options.python,
            web_client: OnceLock::new(),
            links: Links::default(),
            without_tools: Mutex::default(),
            looks: Looks::default(),
            attached: Attached::default(),
            public_url,
            proxies: options
                .imposed
                .trusted_proxies
                .unwrap_or_else(default_proxies),
            setup_code,
            limits: Limits::default(),
        })))
    }

    /// The Python of the browsers, when it is installed.
    pub(crate) fn python(&self) -> Option<&Python> {
        self.0.python.as_ref()
    }

    /// The HTTP client of the web search.
    pub(crate) fn web_client(&self) -> ApiResult<reqwest::Client> {
        if let Some(client) = self.0.web_client.get() {
            return Ok(client.clone());
        }
        let client = tv_providers::Client::for_company_service(tv_providers::Timeouts::default())
            .map_err(ApiError::internal)?;
        Ok(self.0.web_client.get_or_init(|| client).clone())
    }

    /// What is known of the connectors in use.
    pub(crate) fn links(&self) -> &Links {
        &self.0.links
    }

    pub(crate) fn looks(&self) -> &Looks {
        &self.0.looks
    }

    pub(crate) fn attached(&self) -> &Attached {
        &self.0.attached
    }

    fn refusals(&self) -> MutexGuard<'_, HashSet<(String, String)>> {
        let refusals = self.0.without_tools.lock();
        refusals.unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn note_without_tools(&self, provider: &str, model: &str) {
        let model = (provider.to_owned(), model.to_owned());
        self.refusals().insert(model);
    }

    pub(crate) fn is_without_tools(&self, provider: &str, model: &str) -> bool {
        let model = (provider.to_owned(), model.to_owned());
        self.refusals().contains(&model)
    }

    /// Code that the first visitor must type, while there is no administrator.
    /// Print it once on the server output, and nowhere else.
    pub fn setup_code(&self) -> Option<String> {
        self.0.setup_code.display()
    }

    /// Deletes expired data every hour, asks the directory about its people
    /// every few minutes, and looks for what people may want remembered. Run it
    /// beside the server.
    pub async fn maintain(self) {
        let clean = async {
            loop {
                if let Err(error) = self.run(Store::purge_expired).await {
                    tracing::warn!(?error, "expired data was not deleted");
                }
                if let Err(error) = self.forget_absent().await {
                    tracing::warn!(?error, "the accounts of the absent were not forgotten");
                }
                tokio::time::sleep(MAINTENANCE).await;
            }
        };
        tokio::join!(clean, self.watch_directory(), self.clone().remember());
    }

    /// Database and detection model answer.
    pub(crate) async fn check_ready(&self) -> ApiResult<()> {
        self.run(Store::ping).await?;
        if self.0.engine_works.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.check_engine()
            .await
            .map_err(|error| ApiError::unavailable("model_not_ready", error.to_string()))
    }

    /// Runs the detection on a fictitious sample.
    pub(crate) async fn check_engine(&self) -> Result<(), EngineError> {
        let engine = Arc::clone(&self.0.engine);
        let spans =
            tokio::task::spawn_blocking(move || engine.detect(SAMPLE, &DetectOptions::default()))
                .await
                .map_err(|_| EngineError::Detection("the engine crashed".into()))??;
        if spans.is_empty() {
            return Err(EngineError::Detection(
                "nothing was found in the test sample".into(),
            ));
        }
        self.0.engine_works.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Runs a storage operation on a thread where it may block.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> Result<T, DbError> + Send + 'static,
    ) -> ApiResult<T> {
        let shared = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || work(&shared.store))
            .await
            .map_err(ApiError::internal)?
            .map_err(ApiError::from)
    }

    /// For work that already runs where it may block.
    pub(crate) fn store(&self) -> &Store {
        &self.0.store
    }

    pub(crate) fn shared_engine(&self) -> Arc<dyn Engine> {
        Arc::clone(&self.0.engine)
    }

    pub(crate) fn engine(&self) -> &dyn Engine {
        self.0.engine.as_ref()
    }

    pub(crate) fn span_cache(&self) -> &SpanCache {
        &self.0.span_cache
    }

    pub(crate) fn connector(&self) -> &dyn Connector {
        self.0.connector.as_ref()
    }

    pub(crate) fn model_cache(&self) -> &ModelCache {
        &self.0.model_cache
    }

    /// Personal accounts allowed by the configuration of the server.
    pub(crate) fn imposed_personal(&self) -> Option<&[String]> {
        self.0.imposed_personal.as_deref()
    }

    pub(crate) fn imposed_ldap(&self) -> Option<&LdapSettings> {
        self.0.imposed_ldap.as_ref()
    }

    pub(crate) fn imposed_oidc(&self) -> Option<&OidcSettings> {
        self.0.imposed_oidc.as_ref()
    }

    pub(crate) fn sso(&self) -> &Sso {
        &self.0.sso
    }

    /// Wakes the one who asks the directory about its people.
    pub(crate) fn watch(&self) -> &Watch {
        &self.0.watch
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.0.limits
    }

    pub(crate) fn setup(&self) -> &SetupCode {
        &self.0.setup_code
    }

    pub(crate) fn proxies(&self) -> &[IpNet] {
        &self.0.proxies
    }

    pub(crate) fn reader(&self) -> Option<&Worker> {
        self.0.reader.as_ref()
    }

    /// Taken while a file is read.
    pub(crate) fn reading(&self) -> &Turns {
        &self.0.reading
    }

    /// The place of a user while the project of a message is analysed.
    pub(crate) fn preparing(&self) -> &Turns {
        &self.0.preparing
    }

    /// Taken while texts are searched for sensitive values.
    pub(crate) fn analysing(&self) -> &Turns {
        &self.0.analysing
    }

    /// Passes of the large analyses, for the whole process.
    pub(crate) fn admission(&self) -> &Arc<Admission> {
        &self.0.admission
    }

    pub(crate) fn ahead(&self) -> &Ahead {
        &self.0.ahead
    }

    /// What happens in the conversations right now.
    pub(crate) fn live(&self) -> &Live {
        &self.0.live
    }

    pub(crate) fn serves_https(&self) -> bool {
        self.0.serves_https
    }

    pub(crate) fn public_url(&self) -> Option<&Url> {
        self.0.public_url.as_ref()
    }

    pub(crate) fn is_public_url(&self, page: &Url) -> bool {
        self.public_url()
            .is_some_and(|url| url.origin() == page.origin())
    }
}

/// Creates, updates or removes the connection that the configuration imposes.
fn impose_connection(store: &Store, imposed: Option<&Secret>) -> Result<(), StartError> {
    /// The credentials beside these fields are read by the provider layer.
    #[derive(Deserialize)]
    struct Options {
        #[serde(default)]
        name: String,
        #[serde(default)]
        allowed_models: Vec<String>,
        #[serde(default)]
        groups: Vec<String>,
    }
    let Some(imposed) = imposed else {
        return Ok(store.impose_connection(None)?);
    };
    // The cause could quote a part of the credentials.
    let invalid = |reason: &str| StartError::Setting {
        setting: "company connection",
        reason: reason.into(),
    };
    let account = Account::from_json(imposed.expose())
        .map_err(|_| invalid("expected the JSON form of an AI account"))?;
    let options: Options = serde_json::from_str(imposed.expose())
        .map_err(|_| invalid("name is a text, allowed_models and groups are lists of texts"))?;
    let name = match options.name.trim() {
        "" => account.kind().label(),
        name => name,
    };
    store.impose_connection(Some(&NewConnection {
        provider: account.kind().id(),
        name,
        credentials: &credentials(&account),
        hint: &account.hint(),
        allowed_models: &options.allowed_models,
        groups: &options.groups,
        managed: true,
    }))?;
    Ok(())
}

fn parse_public_url(text: &str) -> Result<Url, StartError> {
    Url::parse(text)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.path() == "/")
        .ok_or_else(|| StartError::Setting {
            setting: "public URL",
            reason: "expected an address such as https://veil.example.com".into(),
        })
}
