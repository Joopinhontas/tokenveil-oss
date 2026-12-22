//! What asks a running program to stop.

use std::future::Future;
use std::io;
use std::time::Duration;

/// Time left to running requests after a stop signal. Docker kills the process
/// ten seconds after the signal.
pub const DRAIN: Duration = Duration::from_secs(8);

/// Ends with SIGTERM or SIGINT.
#[cfg(unix)]
pub fn requested() -> io::Result<impl Future<Output = ()> + Send> {
    use tokio::signal::unix::{signal, SignalKind};

    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        tracing::info!("stop requested, finishing running requests");
    })
}

/// Ends with Ctrl+C, or when the window closes.
#[cfg(windows)]
pub fn requested() -> io::Result<impl Future<Output = ()> + Send> {
    use tokio::signal::windows::{ctrl_c, ctrl_close};

    let mut interrupt = ctrl_c()?;
    let mut close = ctrl_close()?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = close.recv() => {}
        }
        tracing::info!("stop requested, finishing running requests");
    })
}
