//! The Python that the browsers run: [Pyodide], served by this server and by
//! nobody else. Its files are beside the program, like the detection models,
//! because they are many times larger than the web application and most
//! companies never need them. Each one is compared with the checksum of
//! `python.json` before it is served.
//!
//! [Pyodide]: https://pyodide.org

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ring::digest;
use serde::Deserialize;

/// Version, checksums and origin of the files.
const MANIFEST: &str = include_str!("../../python.json");

#[derive(Deserialize)]
struct Manifest {
    version: String,
    files: BTreeMap<String, File>,
}

#[derive(Deserialize)]
struct File {
    sha256: String,
    media: String,
}

/// A directory where every file is the expected one.
pub struct Python {
    directory: PathBuf,
    manifest: Manifest,
}

impl Python {
    /// Checks a directory filled by `tools/python/fetch.sh`. `None`, with the
    /// reason in the log, when a file is missing or is not the expected one:
    /// code is then unavailable.
    pub fn open(directory: &Path) -> Option<Self> {
        Self::open_as(directory, MANIFEST)
    }

    /// The same with the checksums of another `python.json`. Whoever gives
    /// them answers for what the browsers will run.
    pub fn open_as(directory: &Path, manifest: &str) -> Option<Self> {
        let manifest: Manifest = match serde_json::from_str(manifest) {
            Ok(manifest) => manifest,
            Err(error) => {
                tracing::error!(%error, "the list of the files of Python is not valid");
                return None;
            }
        };
        let python = Self {
            directory: directory.to_owned(),
            manifest,
        };
        let mut names = python.manifest.files.keys();
        if let Some(wrong) = names.find(|name| python.read(name).is_none()) {
            tracing::warn!(
                file = wrong,
                directory = %directory.display(),
                "Python for the browsers is incomplete, so nobody can run code"
            );
            return None;
        }
        Some(python)
    }

    /// Part of the addresses, so that browsers can keep the files for ever.
    pub fn version(&self) -> &str {
        &self.manifest.version
    }

    /// Names of the files that a page needs.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.manifest.files.keys().map(String::as_str)
    }

    /// The content and the media type of a file, checked again each time.
    pub fn read(&self, name: &str) -> Option<(Vec<u8>, &str)> {
        let (name, file) = self.manifest.files.get_key_value(name)?;
        let bytes = std::fs::read(self.directory.join(name)).ok()?;
        let found = digest::digest(&digest::SHA256, &bytes);
        let found: String = found.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        (found == file.sha256).then_some((bytes, file.media.as_str()))
    }
}

/// The document where Python runs, and the policy it is served with. The
/// document has no origin, so it has no cookie, no storage and no access to
/// the page. The policy lets it run its own script and what it receives, and
/// closes the network. That of the page itself does not change.
pub struct Frame {
    pub html: String,
    pub policy: String,
}

pub static FRAME: LazyLock<Frame> = LazyLock::new(|| {
    let worker = serde_json::Value::from(include_str!("frame/worker.js")).to_string();
    // Nothing in the text may close the element that holds it.
    let worker = worker.replace('<', "\\u003c");
    let script = format!(
        "const WORKER = {worker};\n{}",
        include_str!("frame/frame.js")
    );
    let hash = STANDARD.encode(digest::digest(&digest::SHA256, script.as_bytes()));
    Frame {
        html: format!(
            "<!doctype html><meta charset=\"utf-8\"><title>Python</title><script>{script}</script>"
        ),
        policy: format!(
            "default-src 'none'; script-src 'sha256-{hash}' blob: 'wasm-unsafe-eval'; \
             worker-src blob:; connect-src 'none'; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'self'; sandbox allow-scripts"
        ),
    }
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_file_is_never_served() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("pyodide.mjs");
        assert!(Python::open(directory.path()).is_none());

        std::fs::write(&file, "abc").unwrap();
        assert!(Python::open(directory.path()).is_none());
        let known = r#"{"version": "1", "files": {"pyodide.mjs": {"media": "text/javascript",
            "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}}}"#;
        let python = Python::open_as(directory.path(), known).unwrap();
        assert!(python.read("pyodide.mjs").is_some());
        assert!(python.read("../pyodide.mjs").is_none());
        std::fs::write(&file, "abd").unwrap();
        assert!(python.read("pyodide.mjs").is_none(), "changed since");
    }

    #[test]
    fn the_frame_is_one_script() {
        assert_eq!(FRAME.html.matches("<script").count(), 1);
        assert_eq!(FRAME.html.matches("</script").count(), 1);
        assert!(!FRAME.policy.contains("unsafe-inline") && !FRAME.policy.contains(" 'unsafe-eval"));
    }
}
