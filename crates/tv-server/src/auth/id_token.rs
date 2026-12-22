//! Verification of the ID tokens of an SSO provider.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use ring::signature::{self, RsaPublicKeyComponents, UnparsedPublicKey};
use serde::Deserialize;
use serde_json::{Map, Value};

/// Difference tolerated between two clocks, in seconds.
const CLOCK: f64 = 60.0;

#[derive(Debug, Clone, Deserialize)]
pub struct Key {
    kty: String,
    kid: Option<String>,
    #[serde(rename = "use")]
    usage: Option<String>,
    alg: Option<String>,
    crv: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
    y: Option<String>,
}

#[derive(Deserialize)]
pub struct KeySet {
    /// Read one by one: a key of an unknown form must not hide the others.
    pub keys: Vec<Value>,
}

/// What a token is for. One kind is never accepted in place of the other.
#[derive(Clone, Copy)]
pub enum Purpose<'a> {
    /// Somebody signs in, with the nonce of this sign-in.
    SignIn { nonce: &'a str },
    /// The provider tells that a session ended (back-channel logout).
    SignOut,
}

pub struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub purpose: Purpose<'a>,
    /// Seconds since 1970.
    pub now: f64,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("the token is not readable")]
    Unreadable,
    #[error("the signature algorithm is not accepted")]
    Algorithm,
    #[error("the signing key is unknown")]
    UnknownKey,
    #[error("the signature is wrong")]
    Signature,
    #[error("the claim {0} is wrong")]
    Claim(&'static str),
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
    crit: Option<Value>,
}

/// Event that a logout token announces.
const LOGOUT: &str = "http://schemas.openid.net/event/backchannel-logout";
/// Age of a logout token that does not say when it expires, in seconds.
const LOGOUT_AGE: f64 = 300.0;

/// Checks the signature first, then every claim. Returns the claims.
pub fn verify(
    token: &str,
    keys: &[Key],
    expected: &Expected<'_>,
) -> Result<Map<String, Value>, TokenError> {
    let (message, signature) = token.rsplit_once('.').ok_or(TokenError::Unreadable)?;
    let (header, payload) = message.split_once('.').ok_or(TokenError::Unreadable)?;
    let header: Header = read(header)?;
    if header.crit.is_some() {
        return Err(TokenError::Unreadable);
    }
    let signature = decode(signature)?;
    check_signature(&header, keys, message.as_bytes(), &signature)?;
    let claims: Map<String, Value> = read(payload)?;
    check_claims(&claims, expected)?;
    Ok(claims)
}

fn decode(text: &str) -> Result<Vec<u8>, TokenError> {
    URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| TokenError::Unreadable)
}

fn read<T: serde::de::DeserializeOwned>(part: &str) -> Result<T, TokenError> {
    serde_json::from_slice(&decode(part)?).map_err(|_| TokenError::Unreadable)
}

fn check_signature(
    header: &Header,
    keys: &[Key],
    message: &[u8],
    signature: &[u8],
) -> Result<(), TokenError> {
    // Neither "none" nor the HMAC family, which would accept a token signed
    // with a public value.
    let (kty, crv) = match header.alg.as_str() {
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" => ("RSA", None),
        "ES256" => ("EC", Some("P-256")),
        "ES384" => ("EC", Some("P-384")),
        "EdDSA" => ("OKP", Some("Ed25519")),
        _ => return Err(TokenError::Algorithm),
    };
    let mut known = keys
        .iter()
        .filter(|key| {
            key.kty == kty
                && crv.is_none_or(|crv| key.crv.as_deref() == Some(crv))
                && key.usage.as_deref().is_none_or(|usage| usage == "sig")
                && key.alg.as_ref().is_none_or(|alg| *alg == header.alg)
                && (header.kid.is_none() || key.kid == header.kid)
        })
        .peekable();
    if known.peek().is_none() {
        return Err(TokenError::UnknownKey);
    }
    if known.any(|key| key.accepts(&header.alg, message, signature)) {
        Ok(())
    } else {
        Err(TokenError::Signature)
    }
}

impl Key {
    fn accepts(&self, alg: &str, message: &[u8], signature: &[u8]) -> bool {
        let part = |text: &Option<String>| decode(text.as_deref()?).ok();
        let rsa: &'static signature::RsaParameters = match alg {
            "RS256" => &signature::RSA_PKCS1_2048_8192_SHA256,
            "RS384" => &signature::RSA_PKCS1_2048_8192_SHA384,
            "RS512" => &signature::RSA_PKCS1_2048_8192_SHA512,
            "PS256" => &signature::RSA_PSS_2048_8192_SHA256,
            "PS384" => &signature::RSA_PSS_2048_8192_SHA384,
            "PS512" => &signature::RSA_PSS_2048_8192_SHA512,
            "ES256" | "ES384" => {
                let (Some(x), Some(y)) = (part(&self.x), part(&self.y)) else {
                    return false;
                };
                let curve: &'static dyn signature::VerificationAlgorithm = if alg == "ES256" {
                    &signature::ECDSA_P256_SHA256_FIXED
                } else {
                    &signature::ECDSA_P384_SHA384_FIXED
                };
                let point = [&[4], x.as_slice(), y.as_slice()].concat();
                return UnparsedPublicKey::new(curve, point)
                    .verify(message, signature)
                    .is_ok();
            }
            "EdDSA" => {
                return part(&self.x).is_some_and(|x| {
                    UnparsedPublicKey::new(&signature::ED25519, x)
                        .verify(message, signature)
                        .is_ok()
                })
            }
            _ => return false,
        };
        let (Some(n), Some(e)) = (part(&self.n), part(&self.e)) else {
            return false;
        };
        RsaPublicKeyComponents { n, e }
            .verify(rsa, message, signature)
            .is_ok()
    }
}

fn check_claims(claims: &Map<String, Value>, expected: &Expected<'_>) -> Result<(), TokenError> {
    let text = |name: &str| claims.get(name).and_then(Value::as_str);
    let time = |name: &str| claims.get(name).and_then(Value::as_f64);
    let check = |name, right: bool| {
        if right {
            Ok(())
        } else {
            Err(TokenError::Claim(name))
        }
    };
    check("iss", text("iss") == Some(expected.issuer))?;
    let (for_us, others) = match claims.get("aud") {
        Some(Value::String(aud)) => (aud == expected.client_id, false),
        Some(Value::Array(list)) => (
            list.iter().any(|aud| aud == expected.client_id),
            list.len() > 1,
        ),
        _ => (false, false),
    };
    check("aud", for_us)?;
    match claims.get("azp") {
        Some(azp) => check("azp", azp == expected.client_id)?,
        None => check("azp", !others)?,
    }
    let fresh = match (time("exp"), expected.purpose) {
        (Some(at), _) => at > expected.now - CLOCK,
        (None, Purpose::SignIn { .. }) => false,
        // It was not required in the first providers.
        (None, Purpose::SignOut) => {
            claims.get("exp").is_none()
                && time("iat").is_some_and(|at| at > expected.now - LOGOUT_AGE)
        }
    };
    check("exp", fresh)?;
    check(
        "iat",
        time("iat").is_some_and(|at| at < expected.now + CLOCK),
    )?;
    check(
        "nbf",
        claims.get("nbf").is_none() || time("nbf").is_some_and(|at| at < expected.now + CLOCK),
    )?;
    let named = |name: &str| text(name).is_some_and(|value| !value.is_empty());
    match expected.purpose {
        Purpose::SignIn { nonce } => {
            check("nonce", text("nonce") == Some(nonce))?;
            check("sub", named("sub"))
        }
        Purpose::SignOut => {
            check("nonce", claims.get("nonce").is_none())?;
            let event = claims.get("events").and_then(|events| events.get(LOGOUT));
            check("events", event.is_some_and(Value::is_object))?;
            check("sub", named("sub") || named("sid"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Public half of a key made for this test, then thrown away.
    const MODULUS: &str = "9CbntWGhVrtSvzd6-MInoM387bhgKte_DxRdl031r24PfYv2jVFHUPCiGLDjL9IAZF3RmMVQeboyh1-BSwYBY4e6NiNS9qu2i8dLkVUxJUiHrJGqmCd1Hnvm4P36GhxK_Ip7qYkNjWX0zcabjPeictjPddoNhqoLHZi1mV93Bg27TdEKCg-yji4ZlLYWdS6wItcj2T-yGqaU1HD1NZr6xCscbQm3MafjP0lKXtq_pKB0lyxwS5zwHQUgS8wnHkf3IpNJ3l3qZCiUVMFkag6Hev0mtUxPfA7jliHW0g4MWBeG3glrd1P5CRo6a_-XHhYZ8chACqoXbGbEQUk4fu8YKQ";
    const PKCS1: &str = "VqLzqhXp1vQIB9AJ0cDqOt0nrPe1K7u9NpjPdTAB3htFPJGXxJs9oR_rJXXxLOAcFQEmQxQ_nr6bVXziZJkHxLXh2VyogsbL269Ka6yS1AVrqunz6mWW1U2eupRIUAZsTJT2kcEnz_XcHAZFCXRnfsaZLG00Rcw-9fD9FMXSoJldP8dO6Gw1Tv-a_3_-VfjeHX3MIpRFqFYD4tiWAnKHbeDJhoA1ihdvm0J5Nn8SBFi3BvPXXRGIP8afVCU0EdzYhf6Re7tvcYJKld_P_VnjUkdqk9gEWTiN68fHY4Sqg-QsXap9QiAUgMYeAvtcCTzJVdohjBBmZqxXW4gJFDvGzA";
    const PSS: &str = "yA4ceA58zLVhD-lPrEyQmneZsKMq803SK82GBBhTkIzPXBlkPkmERfj70zI47ZOFQwJl_3g_US8esygvEMEuwAxoRop02XWYpTN3AjzGAAqYgJIYOOt07Elc5SDJcmDXyT0WU_XVy8L-22QyDLeFOAWiFd0owi4WBBpltXGdr3_jeEb8aiTSxMIgNlRCQweb-AUS5A98gQJAc2mxFXxAUL-82TIQnXFJ8EVsQpJ8lq855NlKmc323jGXEQDhOwLUudRa2z-1Si-sHvFeL__Ygvw7HNt-UFk3cUSub12zaO3gAztR9SWyNO5LsaW8aP2PcJhN5Yip4lsQpOewq5EAYA";

    fn key(alg: Option<&str>) -> Key {
        Key {
            kty: "RSA".into(),
            kid: Some("one".into()),
            usage: None,
            alg: alg.map(str::to_owned),
            crv: None,
            n: Some(MODULUS.into()),
            e: Some("AQAB".into()),
            x: None,
            y: None,
        }
    }

    fn check(
        alg: &str,
        kid: Option<&str>,
        key: Key,
        message: &str,
        signature: &str,
    ) -> Result<(), TokenError> {
        let header = Header {
            alg: alg.into(),
            kid: kid.map(str::to_owned),
            crit: None,
        };
        check_signature(
            &header,
            &[key],
            message.as_bytes(),
            &decode(signature).unwrap(),
        )
    }

    #[test]
    fn a_logout_token_is_not_a_sign_in_token() {
        let check = |purpose, change: &dyn Fn(&mut Map<String, Value>)| {
            let mut claims = serde_json::json!({
                "iss": "https://sso.example", "aud": "us", "iat": 1000.0, "exp": 1100.0,
                "sub": "one", "events": { LOGOUT: {} },
            });
            let claims = claims.as_object_mut().unwrap();
            change(claims);
            let expected = Expected {
                issuer: "https://sso.example",
                client_id: "us",
                purpose,
                now: 1010.0,
            };
            check_claims(claims, &expected)
        };
        let out = |change: &dyn Fn(&mut Map<String, Value>)| check(Purpose::SignOut, change);
        assert_eq!(out(&|_| {}), Ok(()));
        assert_eq!(out(&|c| drop(c.remove("exp"))), Ok(()));
        let wrong = |name| Err(TokenError::Claim(name));
        // An ID token always has a nonce here, and no event.
        assert_eq!(
            out(&|c| drop(c.insert("nonce".into(), "n".into()))),
            wrong("nonce")
        );
        assert_eq!(out(&|c| drop(c.remove("events"))), wrong("events"));
        assert_eq!(out(&|c| drop(c.remove("sub"))), wrong("sub"));
        let old = |c: &mut Map<String, Value>| {
            c.remove("exp");
            c.insert("iat".into(), 100.0.into());
        };
        assert_eq!(out(&old), wrong("exp"));
        let sign_in = Purpose::SignIn { nonce: "n" };
        assert_eq!(check(sign_in, &|_| {}), wrong("nonce"));
        assert_eq!(check(sign_in, &|c| drop(c.remove("exp"))), wrong("exp"));
    }

    #[test]
    fn rsa_signatures() {
        let message = "fictitious message";
        assert_eq!(
            check("RS256", Some("one"), key(None), message, PKCS1),
            Ok(())
        );
        assert_eq!(
            check("PS256", None, key(Some("PS256")), message, PSS),
            Ok(())
        );
        let wrong = Err(TokenError::Signature);
        assert_eq!(
            check("RS256", None, key(None), "other message", PKCS1),
            wrong
        );
        assert_eq!(check("RS256", None, key(None), message, PSS), wrong);
        let unknown = Err(TokenError::UnknownKey);
        assert_eq!(
            check("RS256", Some("two"), key(None), message, PKCS1),
            unknown
        );
        assert_eq!(
            check("RS256", None, key(Some("PS256")), message, PKCS1),
            unknown
        );
        for alg in ["none", "None", "HS256", ""] {
            assert_eq!(
                check(alg, None, key(None), message, PKCS1),
                Err(TokenError::Algorithm)
            );
        }
    }
}
