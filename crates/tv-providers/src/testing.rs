//! A local HTTP server that replays scripted replies and records requests.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::http::{Client, Timeouts};
use crate::{
    ChatEvent, ChatRequest, ChatStream, ProviderError, SafeText, Secret, Tool, ToolAnswer, Turn,
};

#[derive(Debug, Clone)]
pub(crate) struct Received {
    /// `POST /path?query`
    pub(crate) line: String,
    /// Names in lower case.
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl Received {
    pub(crate) fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(n, _)| n == name);
        found.map_or("", |(_, value)| value)
    }

    pub(crate) fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

#[derive(Clone)]
pub(crate) struct Canned {
    status: u16,
    headers: Vec<(&'static str, String)>,
    chunks: Vec<Vec<u8>>,
    /// Keep the connection open after the last chunk.
    stall: bool,
}

impl Canned {
    pub(crate) fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("content-type", "application/json".into())],
            chunks: vec![body.into()],
            stall: false,
        }
    }

    pub(crate) fn stream(content_type: &str, chunks: Vec<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type", content_type.into())],
            chunks,
            stall: false,
        }
    }

    pub(crate) fn sse(body: &str) -> Self {
        Self::stream("text/event-stream; charset=utf-8", vec![body.into()])
    }

    pub(crate) fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub(crate) fn stalled(mut self) -> Self {
        self.stall = true;
        self
    }
}

pub(crate) struct Mock {
    pub(crate) url: String,
    received: Arc<Mutex<Vec<Received>>>,
    closed: mpsc::UnboundedReceiver<()>,
}

impl Mock {
    /// Answers one request per reply, in order.
    pub(crate) async fn start(replies: Vec<Canned>) -> Self {
        Self::strict(replies, |_| None).await
    }

    /// The same, but `refuses` reads each request first, as the provider does.
    pub(crate) async fn strict(
        replies: Vec<Canned>,
        refuses: fn(&Received) -> Option<Canned>,
    ) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let received = Arc::new(Mutex::new(Vec::new()));
        let (notify, closed) = mpsc::unbounded_channel();
        let log = Arc::clone(&received);
        tokio::spawn(async move {
            for reply in replies {
                let (mut socket, _) = listener.accept().await.unwrap();
                let request = read_request(&mut socket).await;
                let reply = refuses(&request).unwrap_or(reply);
                log.lock().unwrap().push(request);
                let mut head = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", reply.status);
                for (name, value) in &reply.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                socket.write_all(head.as_bytes()).await.unwrap();
                for chunk in &reply.chunks {
                    socket.write_all(chunk).await.unwrap();
                    socket.flush().await.unwrap();
                }
                if reply.stall {
                    // Reads nothing until the client leaves.
                    let _ = socket.read(&mut [0; 1]).await;
                    let _ = notify.send(());
                }
            }
        });
        Self {
            url,
            received,
            closed,
        }
    }

    pub(crate) fn requests(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }

    /// Waits until the client closed a stalled connection.
    pub(crate) async fn client_left(&mut self) {
        let wait = tokio::time::timeout(Duration::from_secs(5), self.closed.recv());
        wait.await.unwrap().unwrap();
    }
}

async fn read_request(socket: &mut TcpStream) -> Received {
    let mut bytes = Vec::new();
    let head_end = loop {
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        assert_ne!(socket.read_buf(&mut bytes).await.unwrap(), 0);
    };
    let head = String::from_utf8(bytes[..head_end].to_vec()).unwrap();
    let mut lines = head.split("\r\n");
    let line = lines.next().unwrap().trim_end_matches(" HTTP/1.1").into();
    let headers: Vec<(String, String)> = lines
        .map(|l| l.split_once(':').unwrap())
        .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
        .collect();
    let length = headers.iter().find(|(n, _)| n == "content-length");
    let length: usize = length.map_or(0, |(_, v)| v.parse().unwrap());
    while bytes.len() < head_end + 4 + length {
        assert_ne!(socket.read_buf(&mut bytes).await.unwrap(), 0);
    }
    Received {
        line,
        headers,
        body: String::from_utf8(bytes[head_end + 4..].to_vec()).unwrap(),
    }
}

/// A client that accepts plain HTTP and gives up quickly.
pub(crate) fn client() -> Client {
    let timeouts = Timeouts {
        connect: Duration::from_secs(2),
        first_byte: Duration::from_secs(5),
        idle: Duration::from_millis(300),
        short_call: Duration::from_secs(5),
    };
    Client::build(timeouts, false).unwrap()
}

/// A system prompt and three turns.
pub(crate) fn conversation(model: &str) -> ChatRequest {
    let text = SafeText::from_source_code;
    let turns = vec![
        Turn::user(text("Hello PERSON_1")),
        Turn::assistant(text("Hi")),
        Turn::user(text("Bye")),
    ];
    ChatRequest::new(model, Some(text("Be brief")), turns).unwrap()
}

/// The text of a reply and how it ended.
pub(crate) async fn collect(
    stream: Result<ChatStream, ProviderError>,
) -> (String, Result<ChatEvent, ProviderError>) {
    let mut stream = match stream {
        Ok(stream) => stream,
        Err(error) => return (String::new(), Err(error)),
    };
    let mut text = String::new();
    while let Some(event) = stream.next().await {
        match event {
            Ok(ChatEvent::Text(piece)) => text.push_str(&piece),
            end => {
                assert!(stream.next().await.is_none(), "nothing follows the end");
                return (text, end);
            }
        }
    }
    panic!("the stream ended without saying why");
}

/// The question of a chat with one tool on offer.
pub(crate) fn with_a_tool(model: &str) -> ChatRequest {
    conversation(model).with_tools(vec![Tool {
        name: "search_web".to_owned(),
        description: SafeText::from_source_code("Search the web"),
        input: schema(),
    }])
}

pub(crate) fn schema() -> serde_json::Value {
    serde_json::json!({"type": "object", "properties": {"query": {"type": "string"}}})
}

/// Plays the tool: the turn of the model, then what comes back.
pub(crate) fn answered(model: &str, asked: Turn) -> ChatRequest {
    let answers = asked.calls.iter().map(|call| ToolAnswer {
        id: call.id.clone(),
        name: call.name.clone(),
        text: SafeText::from_source_code("nothing"),
        failed: false,
    });
    let answers = Turn::answers(answers.collect());
    let question = Turn::user(SafeText::from_source_code("Hello PERSON_1"));
    ChatRequest::new(model, None, vec![question, asked, answers]).unwrap()
}

/// Every event of a reply.
pub(crate) async fn events(stream: Result<ChatStream, ProviderError>) -> Vec<ChatEvent> {
    let events: Vec<_> = stream.unwrap().collect().await;
    events.into_iter().map(Result::unwrap).collect()
}

/// The turn that waits for a tool. Checks that the end says so.
pub(crate) fn asked(events: &[ChatEvent]) -> Turn {
    let [.., ChatEvent::Asked(turn), ChatEvent::Done { reason, .. }] = events else {
        panic!("no call in {events:?}");
    };
    assert_eq!(*reason, crate::FinishReason::Tools);
    turn.clone()
}

/// The key of RFC 7515, appendix A.2, public since 2015. In order: n, e, d, p,
/// q, dp, dq, qi.
const RFC_KEY: [&str; 8] = [
    "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp\
     -Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOW\
     vG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUs\
     LA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9k\
     G4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2\
     PAcDTW9gb54h4FRWyuXpoQ",
    "AQAB",
    "Eq5xpGnNCivDflJsRQBXHx1hdR1k6Ulwe2JZD50LpXyWPEAeP88vLNO97IjlA7_G\
     Q5sLKMgvfTeXZx9SE-7YwVol2NXOoAJe46sui395IW_GO-pWJ1O0BkTGoVEn2bKV\
     RUCgu-GjBVaYLU6f3l9kJfFNS3E0QbVdxzubSu3Mkqzjkn439X0M_V51gfpRLI9J\
     YanrC4D4qAdGcopV_0ZHHzQlBjudU2QvXt4ehNYTCBr6XCLQUShb1juUO1ZdiYoF\
     aFQT5Tw8bGUl_x_jTj3ccPDVZFD9pIuhLhBOneufuBiB4cS98l2SR_RQyGWSeWjn\
     czT0QU91p1DhOVRuOopznQ",
    "4BzEEOtIpmVdVEZNCqS7baC4crd0pqnRH_5IB3jw3bcxGn6QLvnEtfdUdiYrqBds\
     s1l58BQ3KhooKeQTa9AB0Hw_Py5PJdTJNPY8cQn7ouZ2KKDcmnPGBY5t7yLc1QlQ\
     5xHdwW1VhvKn-nXqhJTBgIPgtldC-KDV5z-y2XDwGUc",
    "uQPEfgmVtjL0Uyyx88GZFF1fOunH3-7cepKmtH4pxhtCoHqpWmT8YAmZxaewHgHA\
     jLYsp1ZSe7zFYHj7C6ul7TjeLQeZD_YwD66t62wDmpe_HlB-TnBA-njbglfIsRLt\
     XlnDzQkv5dTltRJ11BKBBypeeF6689rjcJIDEz9RWdc",
    "BwKfV3Akq5_MFZDFZCnW-wzl-CCo83WoZvnLQwCTeDv8uzluRSnm71I3QCLdhrqE\
     2e9YkxvuxdBfpT_PI7Yz-FOKnu1R6HsJeDCjn12Sk3vmAktV2zb34MCdy7cpdTh_\
     YVr7tss2u6vneTwrA86rZtu5Mbr1C1XsmvkxHQAdYo0",
    "h_96-mK1R_7glhsum81dZxjTnYynPbZpHziZjeeHcXYsXaaMwkOlODsWa7I9xXDo\
     RwbKgB719rrmI2oKr6N3Do9U0ajaHF-NKJnwgjMd2w9cjz3_-kyNlxAr2v4IKhGN\
     pmM5iIgOS1VZnOZ68m6_pbLBSp3nssTdlqvd0tIiTHU",
    "IYd7DHOhrWvxkwPQsRM2tOgrjbcrfvtQJipd-DlcxyVuuM9sQLdgjVk2oy26F0Em\
     pScGLq2MowX7fhd_QJQ3ydy5cY7YIBi87w93IKLEdfnbJtoOPLUW0ITrJReOgo1c\
     q9SbsxYawBgfp_gh6A5603k2-ZQwVK0JKSHuLFkuQ3U",
];

fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let length = content.len() as u32;
    let mut out = vec![tag, 0x82];
    out.extend(&length.to_be_bytes()[2..]);
    if length < 128 {
        out = vec![tag, length as u8];
    } else if length < 256 {
        out = vec![tag, 0x81, length as u8];
    }
    out.extend(content);
    out
}

/// A private key file, as GitHub (PKCS#1) or Google (PKCS#8) writes it.
pub(crate) fn private_key(pkcs8: bool) -> Secret {
    let mut numbers = der(2, &[0]);
    for part in RFC_KEY {
        let mut value = URL_SAFE_NO_PAD.decode(part).unwrap();
        if value[0] > 127 {
            value.insert(0, 0);
        }
        numbers.extend(der(2, &value));
    }
    let mut key = der(0x30, &numbers);
    let mut title = "RSA PRIVATE KEY";
    if pkcs8 {
        let rsa = [6, 9, 42, 134, 72, 134, 247, 13, 1, 1, 1, 5, 0];
        key = der(
            0x30,
            &[der(2, &[0]), der(0x30, &rsa), der(4, &key)].concat(),
        );
        title = "PRIVATE KEY";
    }
    let text = STANDARD.encode(key);
    let lines: Vec<&str> = text
        .as_bytes()
        .chunks(64)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    let lines = lines.join("\n");
    Secret::new(format!(
        "-----BEGIN {title}-----\n{lines}\n-----END {title}-----\n"
    ))
}
