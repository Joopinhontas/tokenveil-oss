//! Listening socket, HTTPS and graceful shutdown.

use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;

use anyhow::{Context, Result};
use axum::Router;
use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
use axum_server::Handle;

use crate::patience::{Patience, STALLED};
use crate::stop;

/// Certificate chain and private key, both in PEM format.
pub struct TlsFiles {
    pub certificate: PathBuf,
    pub key: PathBuf,
}

/// Serves until SIGTERM or SIGINT, then lets running requests finish.
pub async fn serve(address: SocketAddr, tls: Option<TlsFiles>, router: Router) -> Result<()> {
    let listener = TcpListener::bind(address)
        .with_context(|| format!("cannot listen on {address} (setting TOKENVEIL_LISTEN)"))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;

    let handle = Handle::new();
    let (stop, drained) = (stop::requested()?, handle.clone());
    tokio::spawn(async move {
        stop.await;
        drained.graceful_shutdown(Some(stop::DRAIN));
    });

    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    match tls {
        None => {
            tracing::info!(%address, "listening over HTTP");
            let server = axum_server::from_tcp(listener)?.acceptor(Patience(STALLED));
            server.handle(handle).serve(service).await?;
        }
        Some(files) => {
            let config = RustlsConfig::from_pem_file(&files.certificate, &files.key)
                .await
                .with_context(|| {
                    format!(
                        "cannot use the certificate {} with the key {} \
                         (settings TOKENVEIL_TLS_CERT_FILE and TOKENVEIL_TLS_KEY_FILE)",
                        files.certificate.display(),
                        files.key.display()
                    )
                })?;
            tracing::info!(%address, "listening over HTTPS");
            let acceptor = RustlsAcceptor::new(config).acceptor(Patience(STALLED));
            let server = axum_server::from_tcp(listener)?.acceptor(acceptor);
            server.handle(handle).serve(service).await?;
        }
    }
    tracing::info!("stopped");
    Ok(())
}
