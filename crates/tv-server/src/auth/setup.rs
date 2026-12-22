//! One-time code that protects the first visit. Whoever reads the server
//! output is allowed to become the first administrator, a stranger on the
//! network is not.

use std::sync::{Mutex, PoisonError};

use crate::crypto::{random, token_digest, CryptoError};

/// Crockford base 32: no letter that looks like a digit.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LENGTH: usize = 16;

/// Lives in memory only: a restart gives a new code.
#[derive(Default)]
pub struct SetupCode(Mutex<Option<String>>);

impl SetupCode {
    pub fn generate() -> Result<Self, CryptoError> {
        let code = random::<LENGTH>()?
            .iter()
            .map(|byte| char::from(ALPHABET[usize::from(byte % 32)]))
            .collect();
        Ok(Self(Mutex::new(Some(code))))
    }

    /// The code as a person types it, or `None` once used.
    pub fn display(&self) -> Option<String> {
        let code = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        code.as_ref().map(|code| {
            let groups: Vec<&str> = (0..LENGTH).step_by(4).map(|i| &code[i..i + 4]).collect();
            groups.join("-")
        })
    }

    pub fn matches(&self, typed: &str) -> bool {
        let typed: String = typed
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            })
            .collect();
        let code = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Comparing digests makes the comparison time useless to an attacker.
        code.as_ref()
            .is_some_and(|code| token_digest(code) == token_digest(&typed))
    }

    pub fn discard(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_mistakes_that_change_nothing_are_accepted() {
        let code = SetupCode(Mutex::new(Some("0123456789ABCDEF".into())));
        assert_eq!(code.display().unwrap(), "0123-4567-89AB-CDEF");
        assert!(code.matches("0123-4567-89AB-CDEF"));
        assert!(code.matches(" oi23 4567 89ab cdef\n"));
        assert!(!code.matches("0123-4567-89AB-CDEG"));
        assert!(!code.matches(""));
        code.discard();
        assert!(!code.matches("0123-4567-89AB-CDEF"));
        assert!(!code.matches(""));
        assert_eq!(code.display(), None);
    }

    #[test]
    fn codes_differ() {
        let [a, b] = [(); 2].map(|()| SetupCode::generate().unwrap().display());
        assert_ne!(a, b);
    }
}
