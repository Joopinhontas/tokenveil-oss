//! Password hashing with Argon2id, and verification of the PBKDF2 hashes of
//! the Python application.

use std::num::NonZeroU32;
use std::sync::OnceLock;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use ring::pbkdf2;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

use crate::crypto::{random, CryptoError};
use crate::error::{ApiError, ApiResult};

pub const MIN_LENGTH: usize = 12;
/// Hashing cost must not depend on what a stranger sends.
const MAX_LENGTH: usize = 1024;
/// Each computation takes 19 MiB: a burst of logins must not exhaust memory.
static SLOTS: Semaphore = Semaphore::const_new(4);
const LEGACY_ITERATIONS: u32 = 200_000;

/// The password is right.
#[derive(Debug)]
pub struct Verified {
    /// Replacement for a hash made with an older algorithm.
    pub stronger_hash: Option<String>,
}

pub fn check_new(password: &str) -> ApiResult<()> {
    if password.chars().count() < MIN_LENGTH {
        return Err(ApiError::bad_request(
            "weak_password",
            format!("The password must have at least {MIN_LENGTH} characters."),
        ));
    }
    if password.len() > MAX_LENGTH {
        return Err(ApiError::bad_request(
            "weak_password",
            "The password is too long.",
        ));
    }
    Ok(())
}

pub async fn hash(password: &str) -> ApiResult<String> {
    let password = Zeroizing::new(password.to_owned());
    compute(move || hash_now(&password)).await
}

/// Checks `password`. Without a hash, does the same work against a decoy, so
/// that the response time does not tell which accounts exist.
pub async fn verify(password: &str, hash: Option<&str>) -> ApiResult<Option<Verified>> {
    if password.len() > MAX_LENGTH {
        return Ok(None);
    }
    let password = Zeroizing::new(password.to_owned());
    let hash = hash.map(str::to_owned);
    compute(move || {
        let Some(hash) = hash else {
            verify_now(&password, decoy()?);
            return Ok(None);
        };
        if !verify_now(&password, &hash) {
            return Ok(None);
        }
        let stronger_hash = if hash.starts_with("pbkdf2$") {
            Some(hash_now(&password)?)
        } else {
            None
        };
        Ok(Some(Verified { stronger_hash }))
    })
    .await
}

async fn compute<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CryptoError> + Send + 'static,
) -> ApiResult<T> {
    let _slot = SLOTS.acquire().await.map_err(ApiError::internal)?;
    tokio::task::spawn_blocking(work)
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::from)
}

/// Blocks the thread for some tens of milliseconds.
pub fn hash_now(password: &str) -> Result<String, CryptoError> {
    let salt = SaltString::encode_b64(&random::<16>()?).map_err(|_| CryptoError::Random)?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| CryptoError::Random)
}

fn decoy() -> Result<&'static str, CryptoError> {
    static DECOY: OnceLock<String> = OnceLock::new();
    if let Some(hash) = DECOY.get() {
        return Ok(hash);
    }
    let hash = hash_now("decoy")?;
    Ok(DECOY.get_or_init(|| hash))
}

fn verify_now(password: &str, hash: &str) -> bool {
    if hash.starts_with("pbkdf2$") {
        return verify_pbkdf2(password, hash).unwrap_or(false);
    }
    PasswordHash::new(hash).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

/// `pbkdf2$iterations$salt$digest`, or `pbkdf2$salt$digest` for the oldest
/// accounts. Salt and digest are in hexadecimal.
fn verify_pbkdf2(password: &str, hash: &str) -> Option<bool> {
    let parts: Vec<&str> = hash.split('$').collect();
    let (iterations, salt, digest) = match parts[..] {
        [_, iterations, salt, digest] => (iterations.parse().ok()?, salt, digest),
        [_, salt, digest] => (LEGACY_ITERATIONS, salt, digest),
        _ => return None,
    };
    let verdict = pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(iterations)?,
        &unhex(salt)?,
        password.as_bytes(),
        &unhex(digest)?,
    );
    Some(verdict.is_ok())
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: &str = "pbkdf2$00000000000000000000000000000000$";

    #[tokio::test]
    async fn argon2_round_trip() {
        let stored = hash("fictitious-pass").await.unwrap();
        assert!(stored.starts_with("$argon2id$"));
        let verdict = verify("fictitious-pass", Some(&stored)).await.unwrap();
        assert!(verdict.unwrap().stronger_hash.is_none());
        assert!(verify("other", Some(&stored)).await.unwrap().is_none());
        assert!(verify("decoy", None).await.unwrap().is_none());
    }

    /// Hashed by 2.0.0: an update of Argon2 must not lock anybody out.
    #[test]
    fn hash_of_an_earlier_release_still_verifies() {
        const HASHED_BY_2_0_0: &str = "$argon2id$v=19$m=19456,t=2,p=1$K4zBTb5dUImaDw2gEuqcNQ$6hpLHzMTFADQMOB4j6kWCrmR/mf1Girmo8Lxpc/GP8w";
        assert!(verify_now("fictitious-pass", HASHED_BY_2_0_0));
        assert!(!verify_now("other", HASHED_BY_2_0_0));
    }

    #[tokio::test]
    async fn pbkdf2_is_accepted_then_replaced() {
        let mut digest = [0; 32];
        for (prefix, iterations) in [
            (LEGACY.to_owned(), LEGACY_ITERATIONS),
            (LEGACY.replacen("pbkdf2$", "pbkdf2$1000$", 1), 1000),
        ] {
            pbkdf2::derive(
                pbkdf2::PBKDF2_HMAC_SHA256,
                NonZeroU32::new(iterations).unwrap(),
                &[0; 16],
                b"fictitious-pass",
                &mut digest,
            );
            let stored = format!("{prefix}{}", crate::crypto::hex(&digest));
            assert!(verify("wrong", Some(&stored)).await.unwrap().is_none());
            let verdict = verify("fictitious-pass", Some(&stored)).await.unwrap();
            let stronger = verdict.unwrap().stronger_hash.unwrap();
            assert!(verify("fictitious-pass", Some(&stronger))
                .await
                .unwrap()
                .is_some());
        }
    }

    #[test]
    fn malformed_hashes_never_match() {
        for hash in ["", "pbkdf2$", "pbkdf2$0$00$00", "pbkdf2$1$zz$00", "plain"] {
            assert!(!verify_now("", hash), "{hash}");
        }
    }
}
