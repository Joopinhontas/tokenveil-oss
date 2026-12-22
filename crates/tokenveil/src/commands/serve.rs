//! Company server: web application, API and gateway.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use tv_core::Admission;
use tv_gateway::{GatewayConfig, GatewayState, Usage};
use tv_server::{router, DbError, ServerOptions, ServerState, StartError};

use crate::config::Config;
use crate::engine;
use crate::http::{self, TlsFiles};
use crate::logging::LogFormat;
use crate::python;

pub async fn run(config: Config) -> Result<()> {
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");
    let state = ServerState::open(options(&config)?).map_err(explain)?;
    if let Some(code) = state.setup_code() {
        show_setup_code(&code, config.log_format);
    }
    tokio::spawn(state.clone().maintain());
    let tls = config
        .tls_cert_file
        .zip(config.tls_key_file)
        .map(|(certificate, key)| TlsFiles { certificate, key });
    // The route `/gateway/modes` of the server wins over this whole prefix.
    let app = router(state.clone()).nest_service("/gateway", gateway(state)?);
    http::serve(config.listen, tls, app).await
}

/// The gateway of the coding agents, on the accounts and storage of the server.
fn gateway(state: ServerState) -> Result<Router> {
    let shared = Arc::new(state);
    let (options, server) = (shared.clone(), shared.clone());
    let gateway = GatewayState::new(
        shared.gateway_engine(),
        shared.clone(),
        shared.clone(),
        GatewayConfig::default(),
    )?
    .with_admission(shared.gateway_admission())
    .with_accounts(shared.clone(), shared)
    .with_options(move || options.gateway_options())
    .with_usage(move |usage| record_usage(&server, &usage));
    Ok(tv_gateway::router(gateway))
}

/// The reply is already sent: a failure can only be reported.
fn record_usage(server: &ServerState, usage: &Usage) {
    let recorded = server.record_gateway_usage(
        &usage.user,
        usage.provider,
        &usage.model,
        usage.connection.as_deref(),
        (usage.input_tokens, usage.output_tokens),
    );
    if let Err(error) = recorded {
        tracing::warn!(%error, "the tokens of a gateway reply were not counted");
    }
}

pub fn options(config: &Config) -> Result<ServerOptions> {
    let client = tv_providers::Client::new(tv_providers::Timeouts::default())?;
    let engine = engine::load(config.models_dir.as_deref(), config.detection)?;
    let mut reader = tv_server::Worker::this_program(crate::READ_DOCUMENT)?;
    reader.unconfined = config.allow_unisolated_files;
    Ok(ServerOptions {
        data_dir: config.data_dir.clone(),
        key_file: config.master_key_file.clone(),
        engine: Arc::new(engine),
        connector: Arc::new(client),
        serves_https: config.tls_cert_file.is_some(),
        reader: Some(reader),
        python: python::find(config.python_dir.as_deref()),
        imposed: config.imposed(),
        admission: Arc::new(Admission::new(config.admission())),
    })
}

/// A directory of the host mounted in the container is the usual cause.
fn explain(error: StartError) -> anyhow::Error {
    let denied = matches!(
        &error,
        StartError::Store(DbError::Io { reason, .. })
            if reason.kind() == io::ErrorKind::PermissionDenied
    );
    let error = anyhow::Error::new(error);
    if denied {
        error.context(
            "the data directory must belong to the user running TokenVeil \
             (user 10001 in the container image)",
        )
    } else {
        error
    }
}

/// Shown to whoever can read the output of the server, which proves that they
/// installed it.
fn show_setup_code(code: &str, format: LogFormat) {
    match format {
        LogFormat::Text => eprintln!(
            "\n    Open TokenVeil in a browser and enter this setup code:\n\n        {code}\n"
        ),
        LogFormat::Json => tracing::warn!(setup_code = code, "waiting for the first visit"),
    }
}

/// Asks the local server whether it can work. Used by the container runtime.
pub async fn check(config: &Config) -> Result<()> {
    let scheme = match config.tls_cert_file {
        Some(_) => "https",
        None => "http",
    };
    let mut address = config.listen;
    if address.ip().is_unspecified() {
        address.set_ip(match address {
            std::net::SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            std::net::SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    // The certificate is made for the public name, not for this address, and
    // nothing secret is sent.
    let http = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    let answer = http
        .get(format!("{scheme}://{address}/readyz"))
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("the server does not answer on {address}"))?;
    anyhow::ensure!(
        answer.status().is_success(),
        "the server answers on {address} but is not ready ({})",
        answer.status()
    );
    Ok(())
}
