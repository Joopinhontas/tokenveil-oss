//! Reads request bodies, compressed or not, within a size limit.

use std::io::Read;

use axum::http::{header, HeaderMap};

use crate::refusal::Refusal;

pub fn too_large(limit: usize) -> Refusal {
    Refusal::blocked(
        "request_too_large",
        format!(
            "request blocked, it is larger than {} MB",
            limit / (1 << 20)
        ),
    )
}

/// Decompresses `body`. `limit` applies to the result.
pub fn decode(headers: &HeaderMap, body: &[u8], limit: usize) -> Result<String, Refusal> {
    let unreadable = || {
        Refusal::blocked(
            "request_unreadable",
            "request blocked, its body cannot be read",
        )
    };
    let mut encodings = headers.get_all(header::CONTENT_ENCODING).iter();
    let encoding = encodings.next().map_or(Ok("identity"), |v| v.to_str());
    let encoding = encoding.map_err(|_| unreadable())?.to_ascii_lowercase();
    let max = limit as u64 + 1;
    let mut plain = Vec::new();
    let read = match encoding.as_str() {
        _ if encodings.next().is_some() => return Err(unreadable()),
        "identity" => body.take(max).read_to_end(&mut plain),
        "gzip" => flate2::read::MultiGzDecoder::new(body)
            .take(max)
            .read_to_end(&mut plain),
        "zstd" => zstd::stream::read::Decoder::new(body)
            .and_then(|decoder| decoder.take(max).read_to_end(&mut plain)),
        _ => {
            return Err(Refusal::blocked(
                "request_unreadable",
                "request blocked, its compression is not supported",
            ))
        }
    };
    read.map_err(|_| unreadable())?;
    if plain.len() > limit {
        return Err(too_large(limit));
    }
    String::from_utf8(plain).map_err(|_| unreadable())
}
