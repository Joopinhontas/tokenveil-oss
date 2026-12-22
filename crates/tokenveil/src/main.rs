//! Command line of TokenVeil: configuration, wiring and operations.

#[cfg(feature = "server")]
mod backup;
mod commands;
#[cfg(feature = "server")]
mod config;
mod engine;
#[cfg(feature = "server")]
mod http;
mod logging;
#[cfg(feature = "server")]
mod patience;
#[cfg(feature = "server")]
mod python;
mod stop;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::commands::clients::{ClientName, SetupOptions};
#[cfg(feature = "server")]
use crate::commands::server;
use crate::commands::{anonymize, clients, gateway};
use crate::logging::{LogFormat, LogLevel};

#[derive(Parser)]
#[command(version, about = "Self-hosted privacy layer for AI tools")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[cfg(feature = "server")]
    #[command(flatten)]
    Server(server::Command),
    /// Run the gateway of one developer, on this machine.
    Gateway(gateway::Options),
    /// Replace the sensitive values of a text read from standard input.
    Anonymize {
        /// Directory of the detection models. Also read from TOKENVEIL_MODELS_DIR.
        #[arg(long, value_name = "DIR")]
        models: Option<PathBuf>,
        /// Mask amounts of money too. They are left in clear by default.
        #[arg(long)]
        mask_amounts: bool,
    },
    /// Connect Claude Code or Codex to a gateway.
    Setup(SetupOptions),
    /// Put the configuration of Claude Code or Codex back as it was.
    Uninstall { client: ClientName },
    /// Say whether Claude Code and Codex go through a gateway.
    Status,
}

/// Hidden argument of the process that reads one file for the server. It must
/// start before any thread, so it is not a command like the others.
#[cfg(feature = "server")]
pub const READ_DOCUMENT: &str = "read-document";

fn main() -> ExitCode {
    #[cfg(feature = "server")]
    if std::env::args().nth(1).as_deref() == Some(READ_DOCUMENT) {
        return tv_server::run_worker();
    }
    start()
}

#[tokio::main]
async fn start() -> ExitCode {
    logging::hide_panic_messages();
    // Fails only when a provider is already chosen, which cannot be here.
    #[allow(deprecated)] // The alternative, aws-lc, needs cmake to build.
    let _ = rustls::crypto::ring::default_provider().install_default();
    run(Cli::parse()).await.unwrap_or_else(|error| {
        eprintln!("tokenveil: {error:#}");
        ExitCode::FAILURE
    })
}

async fn run(cli: Cli) -> Result<ExitCode> {
    // The server reads in its configuration how to log.
    #[cfg(feature = "server")]
    let configured = matches!(cli.command, Command::Server(_));
    #[cfg(not(feature = "server"))]
    let configured = false;
    if !configured {
        logging::init(LogFormat::Text, LogLevel::Info);
    }
    match cli.command {
        #[cfg(feature = "server")]
        Command::Server(command) => return server::run(command).await,
        Command::Gateway(options) => gateway::run(options).await?,
        Command::Anonymize {
            models,
            mask_amounts,
        } => anonymize::run(models.as_deref(), mask_amounts)?,
        Command::Setup(options) => clients::setup(&options).await?,
        Command::Uninstall { client } => clients::uninstall(client)?,
        Command::Status => return clients::status().await,
    }
    Ok(ExitCode::SUCCESS)
}
