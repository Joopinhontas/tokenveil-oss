//! The binary framing of AWS streams, `application/vnd.amazon.eventstream`.

use serde_json::Value;

use crate::stream::{Decoder, Dialect, Reply};
use crate::ProviderError;

/// Far above any real message, low enough to stop a hostile server.
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// Total length, headers length and their checksum.
const PRELUDE: usize = 12;
const CHECKSUM: usize = 4;
const BROKEN: ProviderError = ProviderError::Protocol("broken event stream");

pub(crate) struct EventStreamDecoder {
    buffer: Vec<u8>,
    dialect: Dialect,
}

impl EventStreamDecoder {
    pub(crate) fn new(dialect: Dialect) -> Self {
        Self {
            buffer: Vec::new(),
            dialect,
        }
    }
}

impl Decoder for EventStreamDecoder {
    fn push(&mut self, chunk: &[u8], reply: &mut Reply) -> Result<(), ProviderError> {
        self.buffer.extend_from_slice(chunk);
        while let Some((message, length)) = Message::read(&self.buffer)? {
            if message.kind == "event" {
                let data: Value = serde_json::from_slice(message.payload).map_err(|_| BROKEN)?;
                // The event's name is outside its data: put them together.
                let event = serde_json::json!({ message.name: data });
                (self.dialect)(&event, reply)?;
            } else {
                let name = Some(message.name.as_str());
                let body = message.payload;
                return Err(ProviderError::from_reply(200, name, None, body, &[]));
            }
            self.buffer.drain(..length);
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
struct Message<'a> {
    /// `event`, `exception` or `error`.
    kind: String,
    name: String,
    payload: &'a [u8],
}

impl<'a> Message<'a> {
    /// The first message of `buffer` and its length, or `None` when the rest
    /// has not arrived yet.
    fn read(buffer: &'a [u8]) -> Result<Option<(Self, usize)>, ProviderError> {
        if buffer.len() < PRELUDE {
            return Ok(None);
        }
        let total = be_u32(buffer, 0)? as usize;
        let headers = be_u32(buffer, 4)? as usize;
        if crc32(&buffer[..8]) != be_u32(buffer, 8)? {
            return Err(BROKEN);
        }
        if total > MAX_MESSAGE || total < PRELUDE + headers + CHECKSUM {
            return Err(BROKEN);
        }
        let Some(message) = buffer.get(..total) else {
            return Ok(None);
        };
        let end = total - CHECKSUM;
        if crc32(&message[..end]) != be_u32(message, end)? {
            return Err(BROKEN);
        }
        let (kind, name) = read_headers(&message[PRELUDE..PRELUDE + headers])?;
        let payload = &message[PRELUDE + headers..end];
        Ok(Some((
            Self {
                kind,
                name,
                payload,
            },
            total,
        )))
    }
}

/// The type of a message and the name of its event or error.
fn read_headers(mut bytes: &[u8]) -> Result<(String, String), ProviderError> {
    let (mut kind, mut name) = (String::new(), String::new());
    while !bytes.is_empty() {
        let length = usize::from(take(&mut bytes, 1)?[0]);
        let header = take(&mut bytes, length)?;
        let length = match take(&mut bytes, 1)?[0] {
            0 | 1 => 0,
            2 => 1,
            3 => 2,
            4 => 4,
            5 | 8 => 8,
            6 | 7 => {
                let length = take(&mut bytes, 2)?;
                usize::from(u16::from_be_bytes([length[0], length[1]]))
            }
            9 => 16,
            _ => return Err(BROKEN),
        };
        let value = take(&mut bytes, length)?;
        let text = || String::from_utf8_lossy(value).into_owned();
        match header {
            b":message-type" => kind = text(),
            b":event-type" | b":exception-type" | b":error-code" => name = text(),
            _ => {}
        }
    }
    Ok((kind, name))
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8], ProviderError> {
    let (head, tail) = bytes.split_at_checked(count).ok_or(BROKEN)?;
    *bytes = tail;
    Ok(head)
}

fn be_u32(bytes: &[u8], at: usize) -> Result<u32, ProviderError> {
    let word = bytes.get(at..at + 4).and_then(|b| b.try_into().ok());
    word.map(u32::from_be_bytes).ok_or(BROKEN)
}

fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut value = i as u32;
            let mut bit = 0;
            while bit < 8 {
                value = (value >> 1) ^ (0xEDB8_8320 * (value & 1));
                bit += 1;
            }
            table[i] = value;
            i += 1;
        }
        table
    };
    let step = |crc: u32, byte: &u8| TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8);
    !bytes.iter().fold(!0, step)
}

#[cfg(test)]
pub(crate) fn encode(kind: &str, name: &str, payload: &str) -> Vec<u8> {
    let name_header = format!(":{kind}-type");
    let mut headers = Vec::new();
    for (header, value) in [(":message-type", kind), (name_header.as_str(), name)] {
        headers.push(header.len() as u8);
        headers.extend(header.as_bytes());
        headers.push(7);
        headers.extend((value.len() as u16).to_be_bytes());
        headers.extend(value.as_bytes());
    }
    let total = PRELUDE + headers.len() + payload.len() + CHECKSUM;
    let mut message = (total as u32).to_be_bytes().to_vec();
    message.extend((headers.len() as u32).to_be_bytes());
    message.extend(crc32(&message).to_be_bytes());
    message.extend(headers);
    message.extend(payload.as_bytes());
    message.extend(crc32(&message).to_be_bytes());
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From `tests/message_deserializer_test.c` of
    /// github.com/awslabs/aws-c-event-stream (Apache-2.0).
    #[test]
    fn official_vectors() {
        let empty = [
            0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x05, 0xc2, 0x48, 0xeb, 0x7d, 0x98,
            0xc8, 0xff,
        ];
        let (message, length) = Message::read(&empty).unwrap().unwrap();
        assert_eq!((message.payload, length), (&b""[..], 16));

        let mut with_header = vec![
            0x00, 0x00, 0x00, 0x3D, 0x00, 0x00, 0x00, 0x20, 0x07, 0xFD, 0x83, 0x96, 0x0C,
        ];
        with_header.extend(b"content-type\x07\x00\x10application/json{'foo':'bar'}");
        with_header.extend([0x8D, 0x9C, 0x08, 0xB1]);
        let (message, length) = Message::read(&with_header).unwrap().unwrap();
        assert_eq!((message.payload, length), (&b"{'foo':'bar'}"[..], 61));

        for position in 0..with_header.len() {
            assert_eq!(Message::read(&with_header[..position]), Ok(None));
            let mut damaged = with_header.clone();
            damaged[position] ^= 1;
            assert_ne!(
                Message::read(&damaged).map(|m| m.map(|(m, _)| m.payload.to_vec())),
                Ok(Some(b"{'foo':'bar'}".to_vec()))
            );
        }
    }
}
