//! JSON-RPC 2.0 over TCP, framed by `Content-Length` headers, as spoken by the
//! Copilot runtime.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::{Host, Url};

use super::runtime_error;
use crate::http::{check_host, is_metadata_address};
use crate::{ProviderError, Secret};

const MAX_HEAD_BYTES: usize = 8 * 1024;
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_WAITING_EVENTS: usize = 10_000;

/// Where the runtime listens: `host:port`.
#[derive(Clone)]
pub(super) struct Address {
    host: Host<String>,
    port: u16,
}

impl Address {
    pub(super) fn parse(address: &str) -> Result<Self, ProviderError> {
        let bad = ProviderError::InvalidAccount("the runtime address must look like host:port");
        // The URL parser normalises every notation of an IP address.
        let url = Url::parse(&format!("http://{}/", address.trim())).map_err(|_| bad.clone())?;
        check_host(&url)?;
        let simple = url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none();
        match (url.host(), url.port()) {
            (Some(host), Some(port)) if simple => Ok(Self {
                host: host.to_owned(),
                port,
            }),
            _ => Err(bad),
        }
    }

    async fn connect(&self) -> Result<TcpStream, ProviderError> {
        let found: Vec<SocketAddr> = match &self.host {
            Host::Ipv4(ip) => vec![(*ip, self.port).into()],
            Host::Ipv6(ip) => vec![(*ip, self.port).into()],
            Host::Domain(name) => tokio::net::lookup_host((name.as_str(), self.port))
                .await
                .map_err(|_| ProviderError::Unreachable)?
                .collect(),
        };
        // The protocol is not encrypted and carries a token.
        if !found.iter().all(|a| is_private(a.ip())) {
            return Err(ProviderError::ForbiddenAddress);
        }
        let socket = TcpStream::connect(found.as_slice()).await;
        socket.map_err(|_| ProviderError::Unreachable)
    }
}

fn is_private(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    let private = match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    };
    private && !is_metadata_address(ip)
}

pub(super) struct Connection {
    socket: TcpStream,
    buffer: Vec<u8>,
    next_id: u64,
    /// Events received while waiting for the reply to a call.
    events: VecDeque<Value>,
    /// Removed from error messages.
    secrets: Vec<Secret>,
}

impl Connection {
    pub(super) async fn open(
        address: &Address,
        secrets: Vec<Secret>,
    ) -> Result<Self, ProviderError> {
        Ok(Self {
            socket: address.connect().await?,
            buffer: Vec::new(),
            next_id: 1,
            events: VecDeque::new(),
            secrets,
        })
    }

    pub(super) async fn call(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, ProviderError> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        loop {
            let mut message = self.read().await?;
            if message.get("method").is_some() {
                self.incoming(message).await?;
            } else if message["id"] == id {
                return match message.get("error").filter(|e| !e.is_null()) {
                    Some(error) => Err(self.error(error)),
                    None => Ok(message["result"].take()),
                };
            }
        }
    }

    /// The parameters of the next `session.event`. Nothing is lost when the
    /// returned future is dropped early.
    pub(super) async fn event(&mut self) -> Result<Value, ProviderError> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Ok(event);
            }
            let message = self.read().await?;
            if message.get("method").is_some() {
                self.incoming(message).await?;
            }
        }
    }

    async fn incoming(&mut self, mut message: Value) -> Result<(), ProviderError> {
        if let Some(id) = message.get("id") {
            // A question to the host, such as a permission. Left unanswered it
            // would block the runtime.
            let refusal = json!({"code": -32601, "message": "not supported"});
            let reply = json!({"jsonrpc": "2.0", "id": id, "error": refusal});
            return self.write(&reply).await;
        }
        if message["method"] == "session.event" {
            if self.events.len() == MAX_WAITING_EVENTS {
                return Err(ProviderError::Protocol("too many events"));
            }
            self.events.push_back(message["params"].take());
        }
        Ok(())
    }

    pub(super) fn error(&self, error: &Value) -> ProviderError {
        let secrets: Vec<&str> = self.secrets.iter().map(Secret::expose).collect();
        runtime_error(error, &secrets)
    }

    async fn write(&mut self, message: &Value) -> Result<(), ProviderError> {
        let body = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        let written = self.socket.write_all(frame.as_bytes()).await;
        written.map_err(|_| ProviderError::Interrupted)
    }

    async fn read(&mut self) -> Result<Value, ProviderError> {
        loop {
            if let Some(message) = take_frame(&mut self.buffer)? {
                return Ok(message);
            }
            match self.socket.read_buf(&mut self.buffer).await {
                Ok(0) | Err(_) => return Err(ProviderError::Interrupted),
                Ok(_) => {}
            }
        }
    }
}

/// Removes one complete message from the start of the buffer.
fn take_frame(buffer: &mut Vec<u8>) -> Result<Option<Value>, ProviderError> {
    const BAD_FRAME: ProviderError = ProviderError::Protocol("the runtime sent a bad frame");
    let Some(head) = buffer.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if buffer.len() > MAX_HEAD_BYTES {
            Err(BAD_FRAME)
        } else {
            Ok(None)
        };
    };
    let length = std::str::from_utf8(&buffer[..head])
        .ok()
        .and_then(|lines| {
            lines.split("\r\n").find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())?
            })
        })
        .filter(|length| *length <= MAX_FRAME_BYTES)
        .ok_or(BAD_FRAME)?;
    let body = head + 4;
    if buffer.len() < body + length {
        return Ok(None);
    }
    let message = serde_json::from_slice(&buffer[body..body + length]).map_err(|_| BAD_FRAME)?;
    buffer.drain(..body + length);
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_may_be_cut_anywhere() {
        let one = "Content-Length: 11\r\n\r\n{\"a\":\"\u{e9}x\"}";
        let two = "Content-Type: x\r\ncontent-length:2\r\n\r\n{}";
        let bytes = [one, two].concat().into_bytes();
        for cut in 0..=bytes.len() {
            let (mut buffer, mut found) = (Vec::new(), Vec::new());
            for part in [&bytes[..cut], &bytes[cut..]] {
                buffer.extend_from_slice(part);
                while let Some(message) = take_frame(&mut buffer).unwrap() {
                    found.push(message);
                }
            }
            assert_eq!(found, [json!({"a": "\u{e9}x"}), json!({})]);
            assert!(buffer.is_empty());
        }
    }

    #[test]
    fn bad_frames_are_refused() {
        for bytes in [
            "Content-Length: 99999999999\r\n\r\n".to_owned(),
            "Content-Length: -1\r\n\r\n".to_owned(),
            "X: 1\r\n\r\n{}".to_owned(),
            "Content-Length: 2\r\n\r\n{]".to_owned(),
            "x".repeat(MAX_HEAD_BYTES + 1),
        ] {
            assert!(take_frame(&mut bytes.clone().into_bytes()).is_err());
        }
    }

    #[test]
    fn the_runtime_must_be_on_a_private_network() {
        for good in ["localhost:4321", "10.0.0.2:4321", "[::1]:4321", "copilot:1"] {
            assert!(Address::parse(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "localhost",
            "localhost:4321/x",
            "user@localhost:4321",
            "169.254.169.254:4321",
            "0xa9fea9fe:4321",
            "metadata.google.internal:4321",
        ] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
        for (ip, private) in [
            ("127.0.0.1", true),
            ("172.17.0.2", true),
            ("::ffff:192.168.1.2", true),
            ("fd12::1", true),
            ("8.8.8.8", false),
            ("::ffff:8.8.8.8", false),
            ("2001:db8::1", false),
            ("fd00:ec2::254", false),
        ] {
            assert_eq!(is_private(ip.parse().unwrap()), private, "{ip}");
        }
    }
}
