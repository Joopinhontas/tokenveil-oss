//! Web search through the SearXNG server of the company.
//!
//! Its address comes from an administrator, never from a user or a model. Only
//! the words of the search are sent, with their tokens. No page of the web is
//! opened here.

use std::time::Duration;

use serde::Deserialize;
use url::Url;

use super::Source;

const LIMIT: Duration = Duration::from_secs(10);
const LARGEST: usize = 2 * 1024 * 1024;
/// Longest search, in characters.
const WORDS: usize = 300;
const RESULTS: usize = 6;
const TITLE: usize = 160;
const ADDRESS: usize = 400;
const EXTRACT: usize = 400;

/// One result, not masked yet.
pub struct Found {
    pub source: Source,
    pub extract: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Unreachable,
    Timeout,
    /// The server sent the request somewhere else: it is not followed.
    Redirected,
    /// SearXNG refuses programs until "json" is among its formats.
    JsonRefused,
    Refused,
    /// Not the answer of a SearXNG server.
    Unexpected,
}

impl Trouble {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unreachable => "search_unreachable",
            Self::Timeout => "search_timeout",
            Self::Redirected => "search_redirected",
            Self::JsonRefused => "search_json_refused",
            Self::Refused => "search_refused",
            Self::Unexpected => "search_unexpected",
        }
    }

    pub fn explained(self) -> &'static str {
        match self {
            Self::Unreachable => "The search server cannot be reached.",
            Self::Timeout => "The search server took too long to answer.",
            Self::Redirected => "The search server redirects to another address. Give that one.",
            Self::JsonRefused => {
                "The search server refuses to answer in JSON. Add \"json\" to \"search.formats\" \
                 in its settings."
            }
            Self::Refused => "The search server refused the request.",
            Self::Unexpected => "The answer is not that of a SearXNG server.",
        }
    }
}

/// The address an administrator typed. `None` when it cannot be one.
pub fn parse_address(text: &str) -> Option<Url> {
    let mut url = Url::parse(text.trim()).ok()?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    if !plain || tv_providers::check_host(&url).is_err() {
        return None;
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Some(url)
}

/// The words to search: one short line, where everything can be seen.
pub fn tidy(query: &str) -> String {
    line(query, WORDS)
}

/// A character that says something without being shown.
fn hidden(c: char) -> bool {
    super::code::unseen(c) && !c.is_control()
}

fn line(text: &str, longest: usize) -> String {
    let text: String = text.chars().filter(|c| !hidden(*c)).collect();
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ").chars().take(longest).collect()
}

#[derive(Deserialize)]
struct Answer {
    results: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    content: Option<String>,
}

/// An address that a person may open. Anything else is dropped.
pub fn web_address(text: &str) -> Option<String> {
    let url = Url::parse(text).ok()?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some();
    let text = url.to_string();
    (plain && text.len() <= ADDRESS).then_some(text)
}

pub async fn search(
    client: &reqwest::Client,
    address: &Url,
    words: &str,
) -> Result<Vec<Found>, Trouble> {
    let url = address.join("search").map_err(|_| Trouble::Unexpected)?;
    // A form rather than an address: addresses end up in logs.
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("q", words)
        .append_pair("format", "json")
        .finish();
    let request = client
        .post(url)
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form);
    let body = tokio::time::timeout(LIMIT, read(request))
        .await
        .map_err(|_| Trouble::Timeout)??;
    let answer: Answer = serde_json::from_slice(&body).map_err(|_| Trouble::Unexpected)?;
    let found = answer.results.into_iter().filter_map(|page| {
        let url = web_address(&page.url)?;
        let title = line(&page.title.unwrap_or_default(), TITLE);
        Some(Found {
            source: Source {
                title: if title.is_empty() { url.clone() } else { title },
                url,
            },
            extract: line(&page.content.unwrap_or_default(), EXTRACT),
        })
    });
    Ok(found.take(RESULTS).collect())
}

async fn read(request: reqwest::RequestBuilder) -> Result<Vec<u8>, Trouble> {
    let unreachable = |error: reqwest::Error| {
        tracing::warn!(error = %error.without_url(), "the search server did not answer");
        Trouble::Unreachable
    };
    let mut answer = request.send().await.map_err(unreachable)?;
    match answer.status().as_u16() {
        200 => {}
        300..=399 => return Err(Trouble::Redirected),
        403 => return Err(Trouble::JsonRefused),
        _ => return Err(Trouble::Refused),
    }
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(unreachable)? {
        if body.len() + chunk.len() > LARGEST {
            return Err(Trouble::Unexpected);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_web_address_is_kept() {
        let kept = |text| parse_address(text).map(|url| url.to_string());
        assert_eq!(
            kept(" http://searx.lan:8080/s ").as_deref(),
            Some("http://searx.lan:8080/s/")
        );
        for text in [
            "searx.lan",
            "ftp://searx.lan",
            "http://me:secret@searx.lan",
            "http://searx.lan/?q=",
            "http://169.254.169.254/",
            "http://metadata.google.internal/",
        ] {
            assert_eq!(kept(text), None, "{text}");
        }
        assert!(web_address("https://example.com/a?b=c").is_some());
        for text in [
            "javascript:alert(1)",
            "data:text/html,x",
            "//example.com",
            "https://me@example.com/",
            &format!("https://example.com/{}", "a".repeat(ADDRESS)),
        ] {
            assert_eq!(web_address(text), None, "{text}");
        }
    }

    #[test]
    fn a_search_is_one_short_line() {
        assert_eq!(tidy(" a\n\tb\u{0}c "), "a b c");
        assert_eq!(
            tidy("a\u{200b}b\u{e0041}\u{202e}"),
            "ab",
            "nothing unseen leaves"
        );
        assert_eq!(tidy(&"é".repeat(WORDS * 2)).chars().count(), WORDS);
    }
}
