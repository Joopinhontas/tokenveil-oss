use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::{ProviderError, Secret};

const BAD_KEY: ProviderError = ProviderError::InvalidAccount("the private key is not valid");

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Signs a JSON web token with RS256. `pem` is a PKCS#8 key (Google) or a
/// PKCS#1 key (GitHub).
pub(crate) fn sign_rs256(
    claims: &Value,
    key_id: Option<&str>,
    pem: &Secret,
) -> Result<Secret, ProviderError> {
    let key = read_pem(pem)?;
    let mut header = json!({"alg": "RS256", "typ": "JWT"});
    if let Some(id) = key_id {
        header["kid"] = json!(id);
    }
    let encode = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let signed = format!("{}.{}", encode(&header), encode(claims));
    let signature = sign(&key, signed.as_bytes())?;
    Ok(Secret::new(format!(
        "{signed}.{}",
        URL_SAFE_NO_PAD.encode(signature)
    )))
}

fn sign(key: &RsaKeyPair, message: &[u8]) -> Result<Vec<u8>, ProviderError> {
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message,
        &mut signature,
    )
    .map_err(|_| BAD_KEY)?;
    Ok(signature)
}

fn read_pem(pem: &Secret) -> Result<RsaKeyPair, ProviderError> {
    // A key copied out of a JSON file may keep its escaped line breaks.
    let text = Zeroizing::new(pem.expose().replace("\\n", "\n"));
    let pkcs1 = text.contains("BEGIN RSA PRIVATE KEY");
    let body: Zeroizing<String> = Zeroizing::new(
        text.lines()
            .filter(|line| !line.starts_with("-----"))
            .flat_map(str::chars)
            .filter(|c| !c.is_whitespace())
            .collect(),
    );
    let der = Zeroizing::new(STANDARD.decode(body.as_bytes()).map_err(|_| BAD_KEY)?);
    if pkcs1 {
        RsaKeyPair::from_der(&der)
    } else {
        RsaKeyPair::from_pkcs8(&der)
    }
    .map_err(|_| BAD_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::private_key;

    /// RFC 7515, appendix A.2.
    #[test]
    fn official_vector() {
        let message = "eyJhbGciOiJSUzI1NiJ9.\
            eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFt\
            cGxlLmNvbS9pc19yb290Ijp0cnVlfQ";
        let expected = "cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7\
            AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4\
            BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K\
            0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqv\
            hJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrB\
            p0igcN_IoypGlUPQGe77Rw";
        for pkcs8 in [false, true] {
            let key = read_pem(&private_key(pkcs8)).unwrap();
            let signature = sign(&key, message.as_bytes()).unwrap();
            assert_eq!(URL_SAFE_NO_PAD.encode(signature), expected);
        }
    }

    #[test]
    fn a_token_has_its_header_and_claims() {
        let escaped = Secret::new(private_key(true).expose().replace('\n', "\\n"));
        let token = sign_rs256(&json!({"iss": "me"}), Some("key 1"), &escaped).unwrap();
        let parts: Vec<&str> = token.expose().split('.').collect();
        let decode = |part: &str| -> Value {
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
        };
        assert_eq!(
            decode(parts[0]),
            json!({"alg": "RS256", "typ": "JWT", "kid": "key 1"})
        );
        assert_eq!(decode(parts[1]), json!({"iss": "me"}));
        assert_eq!(parts.len(), 3);
        let damaged = Secret::new("-----BEGIN PRIVATE KEY-----\nAAAA\n");
        assert!(sign_rs256(&json!({}), None, &damaged).is_err());
    }
}
