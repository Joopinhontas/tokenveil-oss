//! Server-sent events: framing only.

/// One event, as received.
pub struct Event {
    raw: Vec<u8>,
}

impl Event {
    /// Content of the `data` lines, if the event is valid UTF-8.
    pub fn data(&self) -> Option<String> {
        let lines: Vec<&str> = std::str::from_utf8(&self.raw)
            .ok()?
            .lines()
            .filter_map(data_line)
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The lines of the event other than its data.
    pub fn frame(&self) -> Frame {
        let mut frame = Frame::default();
        let mut data_seen = false;
        for line in self.raw.split_inclusive(|&b| b == b'\n') {
            if line.starts_with(b"data:") {
                data_seen = true;
            } else if data_seen {
                frame.after.extend_from_slice(line);
            } else {
                frame.before.extend_from_slice(line);
            }
        }
        frame
    }

    pub fn with_data(&self, data: &str) -> Vec<u8> {
        self.frame().with_data(data)
    }

    pub fn into_raw(self) -> Vec<u8> {
        self.raw
    }
}

#[derive(Default)]
pub struct Frame {
    before: Vec<u8>,
    after: Vec<u8>,
}

impl Frame {
    /// An event with this frame and the given JSON, in which a line break can
    /// only be white space.
    pub fn with_data(&self, data: &str) -> Vec<u8> {
        let data = data.replace('\n', " ");
        let parts: [&[u8]; 5] = [&self.before, b"data: ", data.as_bytes(), b"\n", &self.after];
        parts.concat()
    }
}

fn data_line(line: &str) -> Option<&str> {
    let value = line.strip_prefix("data:")?;
    Some(value.strip_prefix(' ').unwrap_or(value))
}

/// Cuts a byte stream into events.
#[derive(Default)]
pub struct Splitter {
    buffer: Vec<u8>,
    line_start: usize,
    scanned: usize,
}

impl Splitter {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Bytes waiting for the end of their event.
    pub fn pending(&self) -> usize {
        self.buffer.len()
    }

    pub fn next(&mut self) -> Option<Event> {
        while let Some(found) = self.buffer[self.scanned..].iter().position(|&b| b == b'\n') {
            let end = self.scanned + found;
            let blank = matches!(&self.buffer[self.line_start..end], b"" | b"\r");
            self.scanned = end + 1;
            self.line_start = self.scanned;
            if blank {
                let rest = self.buffer.split_off(self.scanned);
                let raw = std::mem::replace(&mut self.buffer, rest);
                self.scanned = 0;
                self.line_start = 0;
                return Some(Event { raw });
            }
        }
        self.scanned = self.buffer.len();
        None
    }

    /// What remains when the stream ends without a final blank line.
    pub fn finish(&mut self) -> Option<Event> {
        let raw = std::mem::take(&mut self.buffer);
        (!raw.is_empty()).then_some(Event { raw })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_events_at_any_byte() {
        let stream =
            b"event: a\r\ndata: {\"x\":1}\r\n\r\n: ping\n\ndata: one\ndata: two\n\ndata: end";
        for cut in 0..stream.len() {
            let mut splitter = Splitter::default();
            let mut events = Vec::new();
            for piece in [&stream[..cut], &stream[cut..]] {
                splitter.push(piece);
                events.extend(std::iter::from_fn(|| splitter.next()));
            }
            events.extend(splitter.finish());
            let data: Vec<_> = events.iter().map(Event::data).collect();
            let expected = [Some("{\"x\":1}"), None, Some("one\ntwo"), Some("end")];
            assert_eq!(data, expected.map(|d| d.map(str::to_owned)), "cut at {cut}");
            let raw: Vec<u8> = events.into_iter().flat_map(Event::into_raw).collect();
            assert_eq!(raw, stream);
        }
    }

    #[test]
    fn replaces_only_the_data() {
        let mut splitter = Splitter::default();
        splitter.push(b"event: a\nid: 1\ndata: old\n\n");
        let event = splitter.next().unwrap();
        assert_eq!(
            event.with_data("new"),
            b"event: a\nid: 1\ndata: new\n\n".to_vec()
        );
    }
}
