//! The whole server with the real engine, for a trial on this machine. The
//! `tokenveil` binary is the one to install.
//!
//!     TOKENVEIL_WEB_DIST=web/dist cargo run --release -p tv-server \
//!         --example preview -- MODELS DATA 127.0.0.1:8620

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use tv_engine::{DefaultEngine, EngineConfig};
use tv_providers::{Client, Timeouts};
use tv_server::{router, run_worker, ImposedSettings, ServerOptions, ServerState, Worker};

const READ_DOCUMENT: &str = "read-document";

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some(READ_DOCUMENT) {
        return run_worker();
    }
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let mut next = || arguments.next().ok_or("usage: preview MODELS DATA ADDRESS");
    let models = next()?;
    let data_dir = next()?.into();
    let address: SocketAddr = next()?.parse()?;
    let state = ServerState::open(ServerOptions {
        data_dir,
        key_file: None,
        engine: Arc::new(DefaultEngine::load(&EngineConfig::new(models))?),
        connector: Arc::new(Client::new(Timeouts::default())?),
        serves_https: false,
        reader: Some(Worker::this_program(READ_DOCUMENT)?),
        python: None,
        imposed: ImposedSettings::default(),
        admission: Arc::new(tv_core::Admission::new(Default::default())),
    })?;
    if let Some(code) = state.setup_code() {
        println!("Setup code: {code}");
    }
    let listener = tokio::net::TcpListener::bind(address).await?;
    println!("Listening on http://{address}");
    tokio::spawn(state.clone().maintain());
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).await?;
    Ok(())
}
