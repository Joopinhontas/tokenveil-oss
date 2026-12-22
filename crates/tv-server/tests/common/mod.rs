//! Test server driven through HTTP requests, with fictitious data only.

#![allow(dead_code)]

mod ai;
pub mod mcp;
pub mod searx;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

pub use ai::FakeAi;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use tv_core::{DetectOptions, Engine, EngineError, EntityType, Span};
use tv_server::{router, ImposedSettings, ServerOptions, ServerState};

pub const PASSWORD: &str = "fictitious-pass-1";

/// End of a question of the AI whose answer is a date of birth.
pub const ASKED: &str = "date of birth of Zoé Lebrun?";

/// Finds a fixed list of names and anything that looks like an address.
/// A text with "MODEL-DOWN" makes it fail. A date is found when the turn before it asks Zoé Lebrun's, and
/// "Perhaps" is a doubtful name.
pub struct FakeEngine;

impl Engine for FakeEngine {
    fn version(&self) -> &str {
        "fake"
    }

    fn detect(&self, text: &str, options: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        if text.contains("MODEL-DOWN") {
            return Err(EngineError::ModelUnavailable("test".into()));
        }
        let names = [
            ("Zoé Lebrun", "PERSON"),
            ("Max Morel", "PERSON"),
            ("alice.martin@example.com", "EMAIL_ADDRESS"),
        ]
        .map(|(word, entity)| (word.to_owned(), EntityType::new(entity).unwrap()));
        let terms = options.custom_terms.iter();
        let terms = terms.map(|(term, entity)| (term.clone(), entity.clone()));
        let mut spans = Vec::new();
        let mut find = |word: &str, entity: &str, score: f32| {
            spans.extend(text.match_indices(word).map(|(start, found)| Span {
                start,
                end: start + found.len(),
                entity: EntityType::new(entity).unwrap(),
                score,
            }));
        };
        if options.previous_turn.contains(ASKED) {
            find("20/11/2001", "DATE_OF_BIRTH", 1.0);
        }
        find("Perhaps", "PERSON", 0.3);
        for (word, entity) in names.into_iter().chain(terms) {
            if options.disabled.contains(&entity) {
                continue;
            }
            for (start, found) in text.match_indices(&word) {
                spans.push(Span {
                    start,
                    end: start + found.len(),
                    entity: entity.clone(),
                    score: 1.0,
                });
            }
        }
        Ok(spans)
    }
}

pub fn options(data_dir: &Path, imposed: ImposedSettings) -> ServerOptions {
    with_ai(data_dir, imposed, Arc::new(FakeAi::start()))
}

fn with_ai(data_dir: &Path, imposed: ImposedSettings, ai: Arc<FakeAi>) -> ServerOptions {
    ServerOptions {
        data_dir: data_dir.to_owned(),
        key_file: None,
        engine: Arc::new(FakeEngine),
        connector: ai,
        serves_https: false,
        reader: None,
        python: None,
        imposed,
        admission: Arc::new(tv_core::Admission::new(tv_core::AdmissionLimits::default())),
    }
}

pub struct App {
    pub state: ServerState,
    router: Router,
    /// Provider behind every AI account.
    pub ai: Arc<FakeAi>,
    pub dir: Arc<tempfile::TempDir>,
}

impl App {
    /// Instance without any account.
    pub fn new() -> Self {
        Self::with(ImposedSettings::default())
    }

    pub fn with(imposed: ImposedSettings) -> Self {
        Self::start(Arc::new(tempfile::tempdir().unwrap()), imposed)
    }

    /// Instance that reads files with this process.
    pub fn with_reader(reader: tv_server::Worker) -> Self {
        Self::adjusted(|options| options.reader = Some(reader))
    }

    /// Instance with other options than the usual ones.
    pub fn adjusted(change: impl FnOnce(&mut ServerOptions)) -> Self {
        let dir = Arc::new(tempfile::tempdir().unwrap());
        let ai = Arc::new(FakeAi::start());
        let mut options = with_ai(dir.path(), ImposedSettings::default(), Arc::clone(&ai));
        change(&mut options);
        let state = ServerState::open(options).unwrap();
        Self {
            router: router(state.clone()),
            state,
            ai,
            dir,
        }
    }

    pub fn start(dir: Arc<tempfile::TempDir>, imposed: ImposedSettings) -> Self {
        let ai = Arc::new(FakeAi::start());
        let options = with_ai(dir.path(), imposed, Arc::clone(&ai));
        let state = ServerState::open(options).unwrap();
        Self {
            router: router(state.clone()),
            state,
            ai,
            dir,
        }
    }

    pub fn visitor(&self) -> Client {
        Client {
            router: self.router.clone(),
            cookie: None,
            headers: HeaderMap::new(),
            connection: None,
            address: "203.0.113.5:1000".parse().unwrap(),
        }
    }

    /// Goes through the setup with the administrator "root".
    pub async fn admin(&self) -> Client {
        let mut client = self.visitor();
        let code = self.state.setup_code().unwrap();
        let body = json!({ "code": code, "username": "root", "password": PASSWORD });
        client.post("/api/setup/admin", body).await.ok();
        client.post("/api/setup/complete", json!({})).await.ok();
        client
    }

    /// Creates a user and signs in.
    pub async fn user(&self, admin: &mut Client, name: &str) -> Client {
        let body = json!({ "username": name, "password": PASSWORD });
        admin.post("/api/admin/users", body).await.ok();
        let mut client = self.visitor();
        client.sign_in(name).await.ok();
        client
    }
}

/// A browser: keeps its session cookie.
#[derive(Clone)]
pub struct Client {
    router: Router,
    pub cookie: Option<String>,
    pub headers: HeaderMap,
    /// What the listener gives to each request.
    pub connection: Option<tv_server::Connection>,
    pub address: SocketAddr,
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    #[track_caller]
    pub fn ok(self) -> Value {
        assert!(self.status.is_success(), "{} {}", self.status, self.text());
        self.json()
    }

    /// Checks the status and returns the error code.
    #[track_caller]
    pub fn refused(self, status: u16) -> String {
        assert_eq!(self.status.as_u16(), status, "{}", self.text());
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }
}

impl Client {
    fn request(&self, method: Method, path: &str, body: Option<Value>) -> Request<Body> {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(cookie) = &self.cookie {
            request = request.header(header::COOKIE, cookie);
        }
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        let body = match body {
            Some(body) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        let mut request = request.body(body).unwrap();
        request.extensions_mut().insert(ConnectInfo(self.address));
        if let Some(connection) = &self.connection {
            request.extensions_mut().insert(connection.clone());
        }
        request
    }

    pub async fn send(&mut self, method: Method, path: &str, body: Option<Value>) -> Answer {
        self.dispatch(self.request(method, path, body)).await
    }

    /// Sends a file as a form of a browser does.
    pub async fn upload(&mut self, path: &str, name: &str, bytes: &[u8]) -> Answer {
        self.upload_with(path, &[], name, bytes).await
    }

    /// The same with fields before the file.
    pub async fn upload_with(
        &mut self,
        path: &str,
        fields: &[(&str, &str)],
        name: &str,
        bytes: &[u8],
    ) -> Answer {
        let field = "--limit\r\ncontent-disposition: form-data; name=";
        let mut head = String::new();
        for (key, value) in fields {
            head += &format!("{field}\"{key}\"\r\n\r\n{value}\r\n");
        }
        head += &format!("{field}\"file\"; filename=\"{name}\"\r\n\r\n");
        let mut body = head.into_bytes();
        body.extend(bytes);
        body.extend(b"\r\n--limit--\r\n");
        let mut request = self.request(Method::POST, path, None);
        let form = "multipart/form-data; boundary=limit".parse().unwrap();
        request.headers_mut().insert(header::CONTENT_TYPE, form);
        *request.body_mut() = Body::from(body);
        self.dispatch(request).await
    }

    /// Body of an answer that is still being written.
    pub async fn open(&self, method: Method, path: &str, body: Value) -> Body {
        let request = self.request(method, path, Some(body));
        let response = self.router.clone().oneshot(request).await.unwrap();
        assert!(response.status().is_success());
        response.into_body()
    }

    /// Status of an answer whose body may never end.
    pub async fn open_status(&self, path: &str) -> StatusCode {
        let request = self.request(Method::GET, path, None);
        self.router.clone().oneshot(request).await.unwrap().status()
    }

    pub async fn dispatch(&mut self, request: Request<Body>) -> Answer {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        if let Some(cookie) = parts.headers.get(header::SET_COOKIE) {
            let cookie = cookie.to_str().unwrap().split(';').next().unwrap();
            self.cookie = (!cookie.ends_with('=')).then(|| cookie.to_owned());
        }
        Answer {
            status: parts.status,
            headers: parts.headers,
            bytes: body.collect().await.unwrap().to_bytes().to_vec(),
        }
    }

    pub async fn get(&mut self, path: &str) -> Answer {
        self.send(Method::GET, path, None).await
    }

    pub async fn post(&mut self, path: &str, body: Value) -> Answer {
        self.send(Method::POST, path, Some(body)).await
    }

    pub async fn patch(&mut self, path: &str, body: Value) -> Answer {
        self.send(Method::PATCH, path, Some(body)).await
    }

    /// Creates an API key and returns a program that uses it.
    pub async fn program(&mut self) -> Client {
        let answer = self.post("/api/keys", json!({ "label": "ci" })).await.ok();
        Client {
            cookie: None,
            headers: HeaderMap::new(),
            ..self.clone()
        }
        .header("x-tv-api-key", answer["key"].as_str().unwrap())
    }

    pub async fn delete(&mut self, path: &str) -> Answer {
        self.send(Method::DELETE, path, None).await
    }

    pub async fn sign_in(&mut self, name: &str) -> Answer {
        let body = json!({ "username": name, "password": PASSWORD });
        self.post("/api/login", body).await
    }

    pub fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.insert(name, value.parse().unwrap());
        self
    }
}
