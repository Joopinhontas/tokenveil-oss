//! Outgoing TLS connections to the servers of the company.

use std::sync::Arc;

use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;

/// Trusts the authorities of the system, `SSL_CERT_FILE` included: this is
/// where a company adds its own.
pub fn client_config() -> Result<ClientConfig, rustls::Error> {
    // Deprecated only for its lack of post-quantum algorithms. The other
    // provider needs cmake, which the build must not depend on.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth())
}
