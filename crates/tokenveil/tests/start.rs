//! What an administrator reads when the server cannot start.
#![allow(clippy::unwrap_used)]

use std::process::Command;

/// Minimal images and fresh machines often lack this package.
#[test]
fn a_machine_without_authorities_is_told_what_to_install() {
    let empty = tempfile::tempdir().unwrap();
    let bundle = empty.path().join("bundle.pem");
    std::fs::write(&bundle, "").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tokenveil"))
        .arg("serve")
        .env("TOKENVEIL_DATA_DIR", empty.path().join("data"))
        .env("SSL_CERT_FILE", &bundle)
        .env("SSL_CERT_DIR", empty.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(said.contains("no certificate authority"), "{said}");
    assert!(said.contains("ca-certificates"), "{said}");
    assert!(said.contains("SSL_CERT_FILE"), "{said}");
}
