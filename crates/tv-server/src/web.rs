//! The web application, embedded in the binary.

use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

struct File {
    name: &'static str,
    plain: &'static [u8],
    brotli: Option<&'static [u8]>,
    gzip: Option<&'static [u8]>,
}

/// Sorted by name.
static FILES: &[File] = include!(concat!(env!("OUT_DIR"), "/web.rs"));

const PAGE: &str = "index.html";
/// Names there change with the content.
const HASHED: &str = "assets/";

/// Answers what no route of the API answered.
pub async fn serve(method: Method, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    // A program must get an error it can read, never a page.
    let is_api = ["api", "gateway"]
        .iter()
        .any(|area| path.split('/').next() == Some(area));
    if is_api || !matches!(method, Method::GET | Method::HEAD) {
        return ApiError::not_found().into_response();
    }
    match find(path) {
        Some(file) => file.answer(&headers),
        // An old page that asks for a file of another version.
        None if path.starts_with(HASHED) => ApiError::not_found().into_response(),
        // The application shows its own pages, `/login` for example.
        None => find(PAGE).map_or_else(
            || ApiError::not_found().into_response(),
            |page| page.answer(&headers),
        ),
    }
}

fn find(name: &str) -> Option<&'static File> {
    FILES
        .binary_search_by(|file| file.name.cmp(name))
        .ok()
        .map(|found| &FILES[found])
}

impl File {
    fn answer(&self, headers: &HeaderMap) -> Response {
        let (encoding, body) = if let Some(body) = self.brotli.filter(|_| accepts(headers, "br")) {
            (Some("br"), body)
        } else if let Some(body) = self.gzip.filter(|_| accepts(headers, "gzip")) {
            (Some("gzip"), body)
        } else {
            (None, self.plain)
        };
        let caching = if self.name.starts_with(HASHED) {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        let mut response = (StatusCode::OK, body).into_response();
        let mut set = |name, value| {
            response
                .headers_mut()
                .insert(name, HeaderValue::from_static(value));
        };
        set(header::CONTENT_TYPE, media_type(self.name));
        set(header::CACHE_CONTROL, caching);
        set(header::VARY, "accept-encoding");
        if let Some(encoding) = encoding {
            set(header::CONTENT_ENCODING, encoding);
        }
        response
    }
}

fn accepts(headers: &HeaderMap, encoding: &str) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|item| {
            let (name, weight) = item.split_once(';').unwrap_or((item, ""));
            name.trim().eq_ignore_ascii_case(encoding) && !matches!(weight.trim(), "q=0" | "q=0.0")
        })
}

fn media_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webmanifest" => "application/manifest+json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_found_and_has_a_known_type() {
        assert!(find(PAGE).is_some());
        for file in FILES {
            assert!(find(file.name).is_some(), "{}", file.name);
            assert_ne!(
                media_type(file.name),
                "application/octet-stream",
                "{}",
                file.name
            );
        }
    }

    #[test]
    fn compression_follows_the_browser() {
        let file = File {
            name: "assets/a.js",
            plain: b"plain",
            brotli: Some(b"brotli"),
            gzip: Some(b"gzip"),
        };
        for (accepted, expected) in [
            ("gzip, deflate, br", Some("br")),
            ("br;q=0, gzip;q=0.5", Some("gzip")),
            ("identity", None),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static(accepted));
            let answer = file.answer(&headers);
            let encoding = answer.headers().get(header::CONTENT_ENCODING);
            assert_eq!(encoding.map(|e| e.to_str().unwrap()), expected);
            assert!(answer.headers()[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .contains("immutable"));
        }
    }
}
