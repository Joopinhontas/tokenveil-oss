//! AWS Signature Version 4, for requests whose body fits in memory.

use std::fmt::Write as _;

use ring::{digest, hmac};
use tv_core::{OutgoingRequest, RequestSigner, StoreError};
use url::{Position, Url};

use crate::jwt::unix_now;
use crate::{ProviderError, Secret};

/// Keys of an IAM user, or temporary keys of a role.
#[derive(Clone)]
pub(crate) struct AwsKeys {
    pub(crate) access: String,
    pub(crate) secret: Secret,
    pub(crate) session: Option<Secret>,
}

/// Signs requests to one AWS service in one region.
pub(super) struct AwsSigner {
    pub(super) keys: AwsKeys,
    pub(super) region: String,
    pub(super) service: &'static str,
}

impl RequestSigner for AwsSigner {
    fn sign(&self, request: &OutgoingRequest<'_>) -> Result<Vec<(String, Secret)>, StoreError> {
        let url = Url::parse(request.url)
            .map_err(|_| StoreError::Unavailable("the address to sign is not valid".to_owned()))?;
        let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let query: Vec<(&str, &str)> = query.iter().map(|(n, v)| (&**n, &**v)).collect();
        let signed = |name: &str| {
            let added = matches!(name, "x-amz-date" | "x-amz-security-token");
            name == "content-type" || (name.starts_with("x-amz-") && !added)
        };
        let headers: Vec<(String, &str)> = request
            .headers
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.as_str()))
            .filter(|(name, _)| signed(name))
            .collect();
        let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (&**n, *v)).collect();
        let unsigned = Unsigned {
            method: request.method,
            host: &url[Position::BeforeHost..Position::AfterPort],
            path: url.path(),
            query: &query,
            headers: &headers,
            body: request.body,
        };
        let signature = unsigned.sign(&self.keys, &self.region, self.service, unix_now());
        let mut added = vec![
            ("x-amz-date".to_owned(), Secret::new(signature.date)),
            (
                "authorization".to_owned(),
                Secret::new(signature.authorization),
            ),
        ];
        let session = self.keys.session.clone();
        added.extend(session.map(|s| ("x-amz-security-token".to_owned(), s)));
        Ok(added)
    }
}

/// The parts of a request that are signed. `path` is the path as sent, and
/// `headers` come on top of the ones a signature adds, in lower case.
pub(crate) struct Unsigned<'a> {
    pub(crate) method: &'a str,
    pub(crate) host: &'a str,
    pub(crate) path: &'a str,
    pub(crate) query: &'a [(&'a str, &'a str)],
    pub(crate) headers: &'a [(&'a str, &'a str)],
    pub(crate) body: &'a [u8],
}

pub(crate) struct Signature {
    /// Value of `x-amz-date`.
    pub(crate) date: String,
    /// Value of `authorization`.
    pub(crate) authorization: String,
}

impl Unsigned<'_> {
    pub(crate) fn sign(
        &self,
        keys: &AwsKeys,
        region: &str,
        service: &str,
        unix_seconds: u64,
    ) -> Signature {
        let date = amz_date(unix_seconds);
        let day = &date[..8];
        let (canonical, signed_headers) = self.canonical(keys, &date);
        let scope = format!("{day}/{region}/{service}/aws4_request");
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{date}\n{scope}\n{}",
            hex(digest::digest(&digest::SHA256, canonical.as_bytes()).as_ref())
        );
        let first = format!("AWS4{}", keys.secret.expose());
        let key = [day, region, service, "aws4_request", &to_sign]
            .iter()
            .fold(first.into_bytes(), |key, part| hmac_sha256(&key, part));
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={}",
            keys.access,
            hex(&key)
        );
        Signature {
            date,
            authorization,
        }
    }

    fn canonical(&self, keys: &AwsKeys, date: &str) -> (String, String) {
        let mut headers = self.headers.to_vec();
        headers.extend([("host", self.host), ("x-amz-date", date)]);
        let session = keys.session.as_ref().map(Secret::expose);
        headers.extend(session.map(|s| ("x-amz-security-token", s)));
        headers.sort_unstable();
        let names: Vec<&str> = headers.iter().map(|(name, _)| *name).collect();
        let names = names.join(";");
        let lines: String = headers
            .iter()
            .map(|(name, value)| format!("{name}:{}\n", value.trim()))
            .collect();
        let segments: Vec<String> = self.path.split('/').map(encode).collect();
        let body = hex(digest::digest(&digest::SHA256, self.body).as_ref());
        let canonical = format!(
            "{}\n{}\n{}\n{lines}\n{names}\n{body}",
            self.method,
            segments.join("/"),
            query_string(self.query),
        );
        (canonical, names)
    }
}

/// The query as it must be both signed and sent.
pub(crate) fn query_string(query: &[(&str, &str)]) -> String {
    let mut pairs: Vec<(String, String)> = query
        .iter()
        .map(|(name, value)| (encode(name), encode(value)))
        .collect();
    pairs.sort();
    let pairs: Vec<String> = pairs.iter().map(|(n, v)| format!("{n}={v}")).collect();
    pairs.join("&")
}

/// Percent-encodes everything but the unreserved characters of RFC 3986.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            // Writing to a string cannot fail.
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The value of a tag in a reply of AWS's older XML services.
pub(crate) fn xml_value<'a>(xml: &'a str, tag: &str) -> Result<&'a str, ProviderError> {
    let value = xml
        .split_once(&format!("<{tag}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{tag}>")));
    value
        .map(|(value, _)| value.trim())
        .ok_or(ProviderError::Protocol("a field is missing in the reply"))
}

fn hmac_sha256(key: &[u8], data: &str) -> Vec<u8> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::sign(&key, data.as_bytes()).as_ref().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `20150830T123600Z`
fn amz_date(unix_seconds: u64) -> String {
    let days = unix_seconds / 86_400;
    let seconds = unix_seconds % 86_400;
    // Civil date from a day count, with years that start in March so that the
    // leap day comes last (Howard Hinnant, "chrono-compatible date algorithms").
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEN: u64 = 1_440_938_160;

    fn keys(session: Option<&str>) -> AwsKeys {
        AwsKeys {
            access: ["AKID", "EXAMPLE"].concat(),
            // Split so that secret scanners do not take it for a real key.
            secret: Secret::new(["wJalrXUtnFEMI/K7MDENG", "+bPxRfiCYEXAMPLEKEY"].concat()),
            session: session.map(Secret::new),
        }
    }

    fn signature(request: &Unsigned, session: Option<&str>) -> String {
        let signed = request.sign(&keys(session), "us-east-1", "service", WHEN);
        assert_eq!(signed.date, "20150830T123600Z");
        let (_, signature) = signed.authorization.rsplit_once('=').unwrap();
        signature.to_owned()
    }

    /// Signatures from the official suite, `aws-signing-test-suite/v4` in
    /// github.com/awslabs/aws-c-auth (Apache-2.0).
    #[test]
    fn official_vectors() {
        let get = Unsigned {
            method: "GET",
            host: "example.amazonaws.com",
            path: "/",
            query: &[],
            headers: &[],
            body: b"",
        };
        let cases = [
            (
                Unsigned { ..get },
                "5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31",
            ),
            (
                Unsigned {
                    method: "POST",
                    ..get
                },
                "5da7c1a2acd57cee7505fc6676e4e544621c30862966e37dddb68e92efbe5d6b",
            ),
            (
                Unsigned {
                    query: &[("Param2", "value2"), ("Param1", "value1")],
                    ..get
                },
                "b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500",
            ),
            (
                Unsigned {
                    path: "/\u{1234}",
                    ..get
                },
                "8318018e0b0f223aa2bbf98705b62bb787dc9c0e678f255a891fd03141be5d85",
            ),
            (
                Unsigned {
                    path: "/example space/",
                    ..get
                },
                "652487583200325589f1fba4c7e578f72c47cb61beeca81406b39ddec1366741",
            ),
            (
                Unsigned {
                    query: &[("\u{1234}", "bar")],
                    ..get
                },
                "2cdec8eed098649ff3a119c94853b13c643bcf08f8b0a1d91e12c9027818dd04",
            ),
        ];
        for (request, expected) in cases {
            assert_eq!(signature(&request, None), expected);
        }
        let token = [
            "6e86291e8372ff2a2260956d9b8aae1d",
            "763fbf315fa00fa31553b73ebf194267",
        ];
        assert_eq!(
            signature(&get, Some(&token.concat())),
            "07ec1639c89043aa0e3e2de82b96708f198cceab042d4a97044c66dd9f74e7f8"
        );
    }

    /// The worked example of AWS's "Signature Version 4" documentation, the
    /// only one with a content type.
    #[test]
    fn documented_example() {
        let request = Unsigned {
            method: "GET",
            host: "iam.amazonaws.com",
            path: "/",
            query: &[("Action", "ListUsers"), ("Version", "2010-05-08")],
            headers: &[(
                "content-type",
                "application/x-www-form-urlencoded; charset=utf-8",
            )],
            body: b"",
        };
        let signed = request.sign(&keys(None), "us-east-1", "iam", WHEN);
        let access = keys(None).access;
        assert_eq!(
            signed.authorization,
            format!(
                "AWS4-HMAC-SHA256 Credential={access}/20150830/us-east-1/iam/aws4_request, \
                 SignedHeaders=content-type;host;x-amz-date, \
                 Signature=5d672d79c15b13162d9279b0855cfba6789a8edb4c82c400e06b5924a6f2b5d7"
            )
        );
    }

    #[test]
    fn a_signer_covers_the_request_as_it_is_sent() {
        let signer = AwsSigner {
            keys: keys(Some("session")),
            region: "eu-west-3".to_owned(),
            service: "bedrock",
        };
        let header = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let headers = [
            header("Content-Type", "application/json"),
            header("X-Amz-Date", "replaced"),
            header("x-amz-target", "t"),
            header("accept", "*/*"),
        ];
        let sign = |url: &str| {
            let request = OutgoingRequest {
                method: "POST",
                url,
                headers: &headers,
                body: b"{}",
            };
            signer.sign(&request)
        };
        let added = sign("https://bedrock.example/model/a%3A0/x?b=2&a=1").unwrap();
        let names: Vec<&str> = added.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["x-amz-date", "authorization", "x-amz-security-token"]
        );
        let names = "SignedHeaders=content-type;host;x-amz-date;x-amz-security-token;x-amz-target,";
        assert!(added[1].1.expose().contains(names));
        assert!(sign("not a url").is_err());
    }

    #[test]
    fn dates_around_leap_days() {
        for (seconds, expected) in [
            (0, "19700101T000000Z"),
            (951_782_399, "20000228T235959Z"),
            (951_782_400, "20000229T000000Z"),
            (1_709_251_200, "20240301T000000Z"),
            (4_107_542_399, "21000228T235959Z"),
            (4_107_542_400, "21000301T000000Z"),
        ] {
            assert_eq!(amz_date(seconds), expected);
        }
    }
}
