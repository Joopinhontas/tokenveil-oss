use std::sync::Arc;
use std::time::Duration;

use tv_core::{
    ActivityLog, DetectOptions, Engine, KeyVerifier, SessionStore, StoreError, UpstreamCredentials,
};

use crate::access::Accounts;
use crate::mask::Masker;
use crate::provider::Upstreams;
use crate::usage::{Usage, UsageLog};

/// What is restored in the arguments of tools other than those that only edit
/// local files: shells, web requests, MCP servers. A prompt injection can make
/// the model send a token anywhere through these.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InCommands {
    /// Strict: real values only reach the screen and the edited files. Commands
    /// on paths or names that are masked fail.
    Nothing,
    /// Agents need names and paths to work, and the model would have the real
    /// ones without the gateway.
    #[default]
    AllButCredentials,
    Everything,
}

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub upstreams: Upstreams,
    /// Forwards images, PDF files and audio, which are not analysed. Off by
    /// default: a screenshot can show any secret.
    pub allow_media: bool,
    pub restore_in_commands: InCommands,
    /// Largest request body, once decompressed.
    pub max_body_bytes: usize,
    /// Longest silence accepted from a provider.
    pub idle_timeout: Duration,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            upstreams: Upstreams::default(),
            allow_media: false,
            restore_in_commands: InCommands::default(),
            max_body_bytes: 32 << 20,
            idle_timeout: Duration::from_secs(600),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error(
        "the HTTPS client cannot start ({0}). Most often this machine has no certificate \
         authority: install the package ca-certificates, or set SSL_CERT_FILE to a PEM file of \
         authorities"
    )]
    Client(#[from] reqwest::Error),
}

type Options = dyn Fn() -> Result<DetectOptions, StoreError> + Send + Sync;

/// Everything the gateway needs. Cheap to clone.
#[derive(Clone)]
pub struct GatewayState {
    pub(crate) masker: Arc<Masker>,
    pub(crate) activity: Arc<dyn ActivityLog>,
    pub(crate) accounts: Option<Accounts>,
    pub(crate) options: Arc<Options>,
    pub(crate) usage: UsageLog,
    pub(crate) config: Arc<GatewayConfig>,
    pub(crate) client: reqwest::Client,
}

impl GatewayState {
    /// A gateway for a single user, who sends his own provider credential.
    pub fn new(
        engine: Arc<dyn Engine>,
        sessions: Arc<dyn SessionStore>,
        activity: Arc<dyn ActivityLog>,
        config: GatewayConfig,
    ) -> Result<Self, GatewayError> {
        // Fails only if the application already chose a provider, which is fine.
        #[allow(deprecated)] // The alternative, aws-lc, needs cmake to build.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            // Following a redirect would send the credential to another host.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(config.idle_timeout)
            .build()?;
        Ok(Self {
            masker: Arc::new(Masker::new(engine, sessions)),
            activity,
            accounts: None,
            options: Arc::new(|| Ok(DetectOptions::default())),
            usage: Arc::new(|_| {}),
            config: Arc::new(config),
            client,
        })
    }

    /// Serves the users of a company: every request needs a TokenVeil key, and
    /// `credentials` decides which account pays for it.
    pub fn with_accounts(
        mut self,
        keys: Arc<dyn KeyVerifier>,
        credentials: Arc<dyn UpstreamCredentials>,
    ) -> Self {
        self.accounts = Some(Accounts { keys, credentials });
        self
    }

    /// Reports the tokens of each reply, from a blocking thread.
    pub fn with_usage(mut self, log: impl Fn(Usage) + Send + Sync + 'static) -> Self {
        self.usage = Arc::new(log);
        self
    }

    /// Large analyses take their turn from `admission`, shared with the rest
    /// of the process. Without it, the gateway has its own, sized for this
    /// machine.
    pub fn with_admission(mut self, admission: Arc<tv_core::Admission>) -> Self {
        self.masker = Arc::new(self.masker.with_admission(admission));
        self
    }

    /// Reads the detection options again for each request.
    pub fn with_options(
        mut self,
        options: impl Fn() -> Result<DetectOptions, StoreError> + Send + Sync + 'static,
    ) -> Self {
        self.options = Arc::new(options);
        self
    }
}
