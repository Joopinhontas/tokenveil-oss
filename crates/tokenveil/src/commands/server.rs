//! Commands of the company server. A program built without them is the one of a
//! developer who has no server: smaller, and able to run on Windows.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::Subcommand;

use crate::commands::{operations, serve};
use crate::config::Config;
use crate::logging;

#[derive(Subcommand)]
pub enum Command {
    /// Run the company server: web application, API and gateway.
    Serve(Options),
    /// Check the server of this machine and say what to fix.
    Doctor(Options),
    /// Succeeds when the local server is ready.
    #[command(hide = true)]
    Healthcheck(Options),
    /// Save the database of the server in one file, while it runs.
    Backup {
        #[command(flatten)]
        server: Options,
        /// File to create, or "-" for standard output. Default: the backups
        /// directory of the data directory.
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Put the master key in the archive. Whoever gets the file can then
        /// read every conversation.
        #[arg(long)]
        include_key: bool,
    },
    /// Put a backup back in place. Stop the server first.
    Restore {
        #[command(flatten)]
        server: Options,
        /// Archive written by "tokenveil backup", or "-" for standard input.
        file: PathBuf,
        /// Overwrite the existing instance, after a copy of its database.
        #[arg(long)]
        replace: bool,
    },
}

/// Commands that work on a company server read its configuration.
#[derive(clap::Args)]
pub struct Options {
    /// Configuration file in TOML format. Also read from TOKENVEIL_CONFIG.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
}

impl Options {
    fn load(&self) -> Result<Config> {
        let config = Config::load(self.config.as_deref())?;
        logging::init(config.log_format, config.log_level);
        Ok(config)
    }
}

pub async fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::Serve(server) => serve::run(server.load()?).await?,
        Command::Doctor(server) => return operations::doctor(&server.load()?).await,
        Command::Healthcheck(server) => serve::check(&server.load()?).await?,
        Command::Backup {
            server,
            output,
            include_key,
        } => operations::backup(&server.load()?, output, include_key)?,
        Command::Restore {
            server,
            file,
            replace,
        } => operations::restore(&server.load()?, &file, replace)?,
    }
    Ok(ExitCode::SUCCESS)
}
