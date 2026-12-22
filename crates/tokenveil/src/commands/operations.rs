//! Day-two operations: one command each.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use tv_server::{Check, CheckState, DirectoryLock, ServerState};

use crate::backup::{self as archive, Destination};
use crate::commands::serve;
use crate::config::Config;

pub fn backup(config: &Config, output: Option<PathBuf>, include_key: bool) -> Result<()> {
    let destination = match output {
        None => Destination::Default,
        Some(path) if path.as_os_str() == "-" => Destination::StandardOutput,
        Some(path) => Destination::File(path),
    };
    let key_file = config.key_file();
    let summary = archive::create(&config.data_dir, &key_file, destination, include_key)?;
    // Standard output may carry the archive itself.
    if let Some(path) = &summary.path {
        eprintln!("Backup written to {}", path.display());
    }
    if summary.key_included {
        eprintln!(
            "WARNING: this file holds the master key. Anyone who gets it can read \
             every conversation: store it encrypted."
        );
    } else {
        eprintln!(
            "WARNING: the master key is not in this file, and the backup is useless \
             without it. Save {} (fingerprint {}) somewhere else, once.",
            key_file.display(),
            summary.key_fingerprints.join(", ")
        );
    }
    Ok(())
}

pub fn restore(config: &Config, file: &Path, replace: bool) -> Result<()> {
    fs::create_dir_all(&config.data_dir)
        .with_context(|| format!("cannot create {}", config.data_dir.display()))?;
    let _lock = DirectoryLock::acquire(&config.data_dir)?;
    let key_file = config.key_file();
    if file.as_os_str() == "-" {
        archive::restore(&config.data_dir, &key_file, io::stdin().lock(), replace)?;
    } else {
        let source = File::open(file).with_context(|| format!("cannot open {}", file.display()))?;
        archive::restore(&config.data_dir, &key_file, source, replace)?;
    }
    eprintln!("Restored. Start the server again.");
    Ok(())
}

/// Same checks as the administration page, plus the running server. Prints
/// nothing sensitive, so the output can be sent to a colleague.
pub async fn doctor(config: &Config) -> Result<ExitCode> {
    let checks = ServerState::inspect(serve::options(config)?)?
        .health()
        .await;
    let server = serve::check(config).await;
    let mut healthy = server.is_ok();
    match server {
        Ok(()) => print_check("ok", "server", "The server answers and is ready."),
        Err(error) => print_check("ERROR", "server", &error.to_string()),
    }
    for check in &checks {
        let Check {
            id, state, detail, ..
        } = check;
        let label = match state {
            CheckState::Ok => "ok",
            CheckState::Warning => "warning",
            CheckState::Error => {
                healthy = false;
                "ERROR"
            }
        };
        print_check(label, id, detail);
    }
    Ok(if healthy {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn print_check(label: &str, id: &str, detail: &str) {
    println!("{label:<8} {id:<12} {detail}");
}
