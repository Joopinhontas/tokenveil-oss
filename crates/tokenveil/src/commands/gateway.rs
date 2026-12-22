//! Local gateway of one developer, who keeps his own provider account.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use clap::Args;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::time::sleep;
use tv_core::{Activity, ActivityLog, MemoryStore, Outcome, StoreError};
use tv_gateway::{router, GatewayConfig, GatewayState, InCommands, Provider};

use crate::{engine, stop};

#[derive(Args)]
pub struct Options {
    /// Address and port, on this machine.
    #[arg(long, default_value = "127.0.0.1:8610")]
    listen: SocketAddr,
    /// Let images and PDF files through although they are not analysed.
    #[arg(long)]
    allow_media: bool,
    /// Put no real value at all in shell commands, web requests and MCP calls.
    /// Commands on masked paths or names then fail.
    #[arg(long)]
    strict_commands: bool,
    /// Mask amounts of money too. They are left in clear by default.
    #[arg(long)]
    mask_amounts: bool,
    /// Directory of the detection models. Also read from TOKENVEIL_MODELS_DIR.
    #[arg(long, value_name = "DIR")]
    models: Option<PathBuf>,
    /// Regional address of the Anthropic API.
    #[arg(long, value_name = "URL")]
    anthropic_url: Option<String>,
    /// Regional address of the OpenAI API.
    #[arg(long, value_name = "URL")]
    openai_url: Option<String>,
}

pub async fn run(options: Options) -> Result<()> {
    // Without accounts, anyone who reaches the port could use the gateway.
    anyhow::ensure!(
        options.listen.ip().is_loopback(),
        "the local gateway only listens on this machine, for example 127.0.0.1:8610: \
         use `tokenveil serve` for several people"
    );
    let mut config = GatewayConfig {
        allow_media: options.allow_media,
        restore_in_commands: if options.strict_commands {
            InCommands::Nothing
        } else {
            InCommands::default()
        },
        ..GatewayConfig::default()
    };
    for (provider, name, url) in [
        (
            Provider::Anthropic,
            "--anthropic-url",
            options.anthropic_url,
        ),
        (Provider::OpenAi, "--openai-url", options.openai_url),
    ] {
        if let Some(url) = url {
            config.upstreams = config.upstreams.with(provider, &url).context(name)?;
        }
    }
    let address = options.listen;
    let listener = TcpListener::bind(address).await.with_context(|| {
        format!("cannot listen on {address}: choose another port with --listen")
    })?;
    let engine = engine::load_for_command(options.models.as_deref())?;
    let state = GatewayState::new(
        Arc::new(engine),
        Arc::new(MemoryStore::default()),
        Arc::new(LogActivity),
        config,
    )?
    .with_options(move || Ok(engine::options(options.mask_amounts)));
    eprintln!(
        "To connect your tools, in another terminal:\n  \
         tokenveil setup claude-code http://{address}\n  \
         tokenveil setup codex http://{address}"
    );
    let (stop, stopping) = (stop::requested()?, Arc::new(Notify::new()));
    let stopped = stopping.clone();
    let service = router(state).into_make_service_with_connect_info::<SocketAddr>();
    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        stop.await;
        stopped.notify_one();
    });
    tokio::select! {
        ended = server => ended?,
        () = async { stopping.notified().await; sleep(stop::DRAIN).await } => {}
    }
    Ok(())
}

/// Writes one log line per request sent: counts, never a value. The gateway
/// itself logs what it blocks.
struct LogActivity;

impl ActivityLog for LogActivity {
    fn record(&self, activity: Activity) -> Result<(), StoreError> {
        if activity.outcome == Outcome::Sent {
            let masked: usize = activity.counts.values().sum();
            tracing::info!(activity.client, activity.model, masked, "sent");
        }
        Ok(())
    }
}
