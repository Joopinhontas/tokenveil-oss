//! Logs go to standard error, so that standard output stays usable in pipes.

use std::io::IsTerminal;

use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::Layer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "server"), allow(dead_code))] // Chosen by its configuration.
pub enum LogFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "server"), allow(dead_code))] // Chosen by its configuration.
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

/// Crates of this workspace. The chosen level applies to them alone: HTTP
/// libraries print headers and bodies at the debug level.
const OWN_TARGETS: [&str; 7] = [
    "tokenveil",
    "tv_core",
    "tv_docs",
    "tv_engine",
    "tv_gateway",
    "tv_providers",
    "tv_server",
];

pub fn init(format: LogFormat, level: LogLevel) {
    let level = match level {
        LogLevel::Error => Level::ERROR,
        LogLevel::Warn => Level::WARN,
        LogLevel::Info => Level::INFO,
        LogLevel::Debug => Level::DEBUG,
    };
    let filter = Targets::new()
        .with_default(level.min(Level::WARN))
        .with_targets(OWN_TARGETS.map(|target| (target, level)));
    let lines = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal());
    let lines = match format {
        LogFormat::Text => lines.with_target(false).boxed(),
        LogFormat::Json => lines.json().flatten_event(true).boxed(),
    };
    tracing_subscriber::registry()
        .with(lines.with_filter(filter))
        .init();
}

/// A panic message can quote the data being processed: only its location is
/// reported.
pub fn hide_panic_messages() {
    std::panic::set_hook(Box::new(|panic| {
        let location = panic.location().map(ToString::to_string);
        tracing::error!(
            location = location.as_deref().unwrap_or("unknown"),
            "internal error, message hidden because it may hold user data"
        );
    }));
}
