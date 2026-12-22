use crate::ProviderError;

/// Far above any real event, low enough to stop a hostile server.
const MAX_EVENT_BYTES: usize = 8 * 1024 * 1024;

/// Incremental server-sent events parser that returns the `data` of each
/// event. Works on bytes, so a character cut between two chunks is safe.
#[derive(Default)]
pub(crate) struct SseParser {
    line: Vec<u8>,
    data: Vec<u8>,
    has_data: bool,
    after_cr: bool,
    started: bool,
}

impl SseParser {
    pub(crate) fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>, ProviderError> {
        let mut events = Vec::new();
        for &byte in chunk {
            // CRLF, LF and CR all end a line. A CR may end a chunk, so the LF
            // that could follow is skipped when it arrives.
            let follows_cr = std::mem::replace(&mut self.after_cr, byte == b'\r');
            match byte {
                b'\n' if follows_cr => {}
                b'\r' | b'\n' => {
                    if let Some(event) = self.end_line()? {
                        events.push(event);
                    }
                }
                _ => self.line.push(byte),
            }
            if self.line.len() + self.data.len() > MAX_EVENT_BYTES {
                return Err(ProviderError::Protocol("event too large"));
            }
        }
        Ok(events)
    }

    fn end_line(&mut self) -> Result<Option<String>, ProviderError> {
        let mut line = std::mem::take(&mut self.line);
        if !std::mem::replace(&mut self.started, true) && line.starts_with(b"\xEF\xBB\xBF") {
            line.drain(..3);
        }
        if line.is_empty() {
            let data = std::mem::take(&mut self.data);
            return if std::mem::take(&mut self.has_data) {
                String::from_utf8(data)
                    .map(Some)
                    .map_err(|_| ProviderError::Protocol("event is not valid UTF-8"))
            } else {
                Ok(None)
            };
        }
        let value = match line.strip_prefix(b"data".as_slice()) {
            Some([b':', b' ', value @ ..] | [b':', value @ ..]) => value,
            Some([]) => &[],
            _ => return Ok(None),
        };
        if std::mem::replace(&mut self.has_data, true) {
            self.data.push(b'\n');
        }
        self.data.extend_from_slice(value);
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str =
        "\u{FEFF}: comment\nevent: delta\ndata: {\"t\":\"h\u{e9}llo \u{1F600}\"}\n\n\
        data: first\r\ndata:second\r\ndata\r\n\r\nid: 1\rdata:  spaced\r\r\
        event: ping\n\ndatabase: no\ndata: [DONE]\n\ndata: unfinished\n";

    fn expected() -> Vec<String> {
        [
            "{\"t\":\"h\u{e9}llo \u{1F600}\"}",
            "first\nsecond\n",
            " spaced",
            "[DONE]",
        ]
        .map(String::from)
        .to_vec()
    }

    fn parse(chunks: &[&[u8]]) -> Vec<String> {
        let mut parser = SseParser::default();
        chunks
            .iter()
            .flat_map(|c| parser.push(c).unwrap())
            .collect()
    }

    #[test]
    fn every_pair_of_cut_points_gives_the_same_events() {
        let bytes = SAMPLE.as_bytes();
        for a in 0..=bytes.len() {
            for b in a..=bytes.len() {
                assert_eq!(
                    parse(&[&bytes[..a], &bytes[a..b], &bytes[b..]]),
                    expected(),
                    "cut at {a} and {b}"
                );
            }
        }
    }

    #[test]
    fn one_byte_at_a_time() {
        let chunks: Vec<&[u8]> = SAMPLE.as_bytes().chunks(1).collect();
        assert_eq!(parse(&chunks), expected());
    }

    #[test]
    fn endless_event_is_refused() {
        let mut parser = SseParser::default();
        let chunk = vec![b'a'; 1024 * 1024];
        let result = (0..20).try_for_each(|_| parser.push(&chunk).map(|_| ()));
        assert_eq!(result, Err(ProviderError::Protocol("event too large")));
    }

    #[test]
    fn invalid_utf8_is_an_error() {
        assert!(SseParser::default().push(b"data: \xFF\n\n").is_err());
    }
}
