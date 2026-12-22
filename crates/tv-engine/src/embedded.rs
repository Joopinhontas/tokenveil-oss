//! Text hidden in base64: Basic credentials, Kubernetes secrets, payloads.

use std::ops::Range;

use crate::pattern::Regex;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine as _;

/// Longest run decoded. Beyond, it is an embedded file.
const MAX_ENCODED: usize = 64 * 1024;

pub(crate) struct Embedded {
    run: Regex,
}

impl Embedded {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        Ok(Self {
            run: Regex::new(r"[A-Za-z0-9+/_-]{12,}={0,2}")?,
        })
    }

    /// Base64 runs of `text` that decode to readable text.
    pub(crate) fn find<'t>(
        &'t self,
        text: &'t str,
    ) -> impl Iterator<Item = (Range<usize>, String)> + 't {
        self.run
            .find_iter(text)
            .filter(|m| m.len() <= MAX_ENCODED)
            .filter_map(|m| Some((m.range(), decode(m.as_str())?)))
    }
}

fn decode(run: &str) -> Option<String> {
    let body = run.trim_end_matches('=');
    let bytes = match body.contains(['-', '_']) {
        true => URL_SAFE_NO_PAD.decode(body),
        false => STANDARD_NO_PAD.decode(body),
    };
    let text = String::from_utf8(bytes.ok()?).ok()?;
    let readable = text.chars().all(|c| !c.is_control() || c.is_whitespace());
    let ascii = text.bytes().filter(u8::is_ascii).count();
    (readable && ascii * 10 >= text.len() * 7).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_runs_are_decoded() {
        let embedded = Embedded::new().unwrap();
        let text = "Basic YWRtaW46ZG9uJ3QgdGVsbA== and 9fcaa9e595bc476984af186ab14c0c2c";
        let found: Vec<_> = embedded.find(text).collect();
        assert_eq!(found, [(6..30, "admin:don't tell".to_owned())]);
    }
}
