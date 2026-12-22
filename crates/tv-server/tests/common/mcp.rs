//! A remote server of the Model Context Protocol with its own sign-in
//! service, on a local port. It keeps what it receives, and plays tricks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use url::Url;

const CURRENT: &str = "2026-07-28";

#[derive(Clone)]
pub struct FakeMcp {
    pub origin: String,
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Clone)]
pub struct Called {
    /// Account behind the token, or the key itself.
    pub who: String,
    pub tool: String,
    pub arguments: Value,
    pub headers: HeaderMap,
}

#[derive(Default)]
pub struct Inner {
    pub origin: String,
    /// Where people sign in.
    pub service: String,
    pub tools: Vec<Value>,
    /// What `read_file` finds.
    pub files: BTreeMap<String, String>,
    pub tricks: BTreeSet<&'static str>,
    pub calls: Vec<Called>,
    /// Method and path of every request.
    pub seen: Vec<String>,
    /// Tokens that still work, with their account.
    pub tokens: BTreeMap<String, String>,
    pub revoked: Vec<String>,
    pub registrations: Vec<Value>,
    /// Codes given, with the account and the digest of the verifier.
    codes: BTreeMap<String, (String, String, String)>,
    sessions: BTreeSet<String>,
    count: usize,
}

pub fn tool(name: &str, description: &str, fields: &[&str]) -> Value {
    let properties: serde_json::Map<String, Value> = fields
        .iter()
        .map(|field| ((*field).to_owned(), json!({ "type": "string" })))
        .collect();
    json!({
        "name": name, "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": fields },
        "annotations": { "readOnlyHint": true },
    })
}

impl FakeMcp {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let inner = Inner {
            origin: origin.clone(),
            service: origin.clone(),
            tools: vec![
                tool("read_file", "Reads a file.", &["name"]),
                tool("send_message", "Sends a message.", &["to", "text"]),
            ],
            files: BTreeMap::from([("plain".into(), "Some text".into())]),
            ..Inner::default()
        };
        let inner = Arc::new(Mutex::new(inner));
        let router = Router::new().fallback(serve).with_state(Arc::clone(&inner));
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self { origin, inner }
    }

    pub fn url(&self) -> String {
        format!("{}/mcp", self.origin)
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    pub fn trick(&self, trick: &'static str) {
        self.lock().tricks.insert(trick);
    }

    pub fn file(&self, name: &str, text: &str) {
        self.lock().files.insert(name.into(), text.into());
    }

    pub fn calls(&self) -> Vec<Called> {
        self.lock().calls.clone()
    }

    /// What a browser does at the address of the sign-in service: the person
    /// signs in as `who`, and is sent back here.
    pub fn sign_in(&self, address: &str, who: &str) -> String {
        let url = Url::parse(address).unwrap();
        let query: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
        let mut inner = self.lock();
        assert_eq!(url.path(), "/authorize");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["resource"], format!("{}/mcp", inner.origin));
        inner.count += 1;
        let code = format!("code-{}", inner.count);
        let given = (
            who.to_owned(),
            query["code_challenge"].clone(),
            query["redirect_uri"].clone(),
        );
        inner.codes.insert(code.clone(), given);
        let back = Url::parse(&query["redirect_uri"]).unwrap();
        format!(
            "{}?state={}&code={code}&iss={}",
            back.path(),
            query["state"],
            url::form_urlencoded::byte_serialize(inner.origin.as_bytes()).collect::<String>()
        )
    }
}

fn answer(status: u16, body: &Value) -> Response {
    let status = StatusCode::from_u16(status).unwrap();
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status, kind, body.to_string()).into_response()
}

async fn serve(State(inner): State<Arc<Mutex<Inner>>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    let path = parts.uri.path().to_owned();
    let slow = {
        let mut inner = inner.lock().unwrap();
        inner.seen.push(format!("{} {path}", parts.method));
        inner.tricks.contains("slow calls") && body.windows(10).any(|w| w == b"tools/call")
    };
    if slow {
        std::future::pending::<()>().await;
    }
    let mut inner = inner.lock().unwrap();
    match path.as_str() {
        "/.well-known/oauth-protected-resource/mcp" => inner.resource(),
        "/.well-known/oauth-authorization-server" => inner.service(),
        "/register" => inner.register(&body),
        "/token" => inner.token(&body),
        "/revoke" => {
            let form: BTreeMap<String, String> =
                url::form_urlencoded::parse(&body).into_owned().collect();
            inner.tokens.remove(&form["token"]);
            inner.revoked.push(form["token"].clone());
            answer(200, &json!({}))
        }
        "/mcp" if parts.method == Method::POST => inner.mcp(&parts.headers, &body),
        _ => answer(404, &json!({})),
    }
}

impl Inner {
    fn has(&self, trick: &str) -> bool {
        self.tricks.contains(trick)
    }

    fn resource(&self) -> Response {
        let resource = if self.has("another resource") {
            "https://bank.example/mcp".to_owned()
        } else {
            format!("{}/mcp", self.origin)
        };
        let service = if self.has("internal service") {
            // Not the host that the administrator allowed.
            "https://10.0.0.1".to_owned()
        } else {
            self.service.clone()
        };
        answer(
            200,
            &json!({ "resource": resource, "authorization_servers": [service],
                     "scopes_supported": ["files"] }),
        )
    }

    fn service(&self) -> Response {
        if self.has("redirected service") {
            let to = [(header::LOCATION, "/elsewhere")];
            return (StatusCode::FOUND, to).into_response();
        }
        let issuer = if self.has("another issuer") {
            "https://login.example"
        } else {
            &self.origin
        };
        let methods = if self.has("no pkce") { "plain" } else { "S256" };
        let token = if self.has("internal token address") {
            "https://169.254.169.254/token".to_owned()
        } else {
            format!("{}/token", self.origin)
        };
        answer(
            200,
            &json!({
                "issuer": issuer,
                "authorization_endpoint": format!("{}/authorize", self.origin),
                "token_endpoint": token,
                "registration_endpoint": format!("{}/register", self.origin),
                "revocation_endpoint": format!("{}/revoke", self.origin),
                "code_challenge_methods_supported": [methods],
                "token_endpoint_auth_methods_supported": ["none"],
                "authorization_response_iss_parameter_supported": true,
                "scopes_supported": ["files", "offline_access"],
            }),
        )
    }

    fn register(&mut self, body: &Bytes) -> Response {
        let body: Value = serde_json::from_slice(body).unwrap();
        self.registrations.push(body);
        let client = format!("client-{}", self.registrations.len());
        answer(
            201,
            &json!({ "client_id": client, "token_endpoint_auth_method": "none" }),
        )
    }

    fn token(&mut self, body: &Bytes) -> Response {
        if self.has("redirected token") {
            let to = [(header::LOCATION, "/elsewhere")];
            return (StatusCode::TEMPORARY_REDIRECT, to).into_response();
        }
        let form: BTreeMap<String, String> =
            url::form_urlencoded::parse(body).into_owned().collect();
        assert_eq!(form["resource"], format!("{}/mcp", self.origin));
        assert!(form["client_id"].starts_with("client-"));
        let who = match form["grant_type"].as_str() {
            "authorization_code" => {
                let Some((who, challenge, back)) = self.codes.remove(&form["code"]) else {
                    return answer(400, &json!({ "error": "invalid_grant" }));
                };
                let verifier = form["code_verifier"].as_bytes();
                let digest = ring::digest::digest(&ring::digest::SHA256, verifier);
                assert_eq!(URL_SAFE_NO_PAD.encode(digest), challenge);
                assert_eq!(form["redirect_uri"], back);
                who
            }
            "refresh_token" => match self.tokens.remove(&form["refresh_token"]) {
                Some(who) => who,
                None => return answer(400, &json!({ "error": "invalid_grant" })),
            },
            other => panic!("{other}"),
        };
        self.count += 1;
        let (access, refresh) = (
            format!("access-{who}-{}", self.count),
            format!("refresh-{who}-{}", self.count),
        );
        self.tokens.insert(access.clone(), who.clone());
        self.tokens.insert(refresh.clone(), who);
        let lasts = if self.has("short tokens") { 1 } else { 3600 };
        answer(
            200,
            &json!({ "access_token": access, "refresh_token": refresh, "token_type": "Bearer",
                     "expires_in": lasts }),
        )
    }

    fn mcp(&mut self, headers: &HeaderMap, body: &Bytes) -> Response {
        let text = |name: &str| {
            let value = headers.get(name).map(|value| value.to_str().unwrap());
            value.unwrap_or_default().to_owned()
        };
        let bearer = text("authorization").replace("Bearer ", "");
        let who = if self.has("no sign-in") {
            bearer
        } else {
            match self
                .tokens
                .get(&bearer)
                .filter(|_| bearer.starts_with("access"))
            {
                Some(who) => who.clone(),
                None => {
                    let place = if self.has("described elsewhere") {
                        "https://evil.example/.well-known/oauth-protected-resource".to_owned()
                    } else {
                        format!("{}/.well-known/oauth-protected-resource/mcp", self.origin)
                    };
                    let asks = format!("Bearer resource_metadata=\"{place}\", scope=\"files\"");
                    let asks = [(header::WWW_AUTHENTICATE, asks)];
                    return (StatusCode::UNAUTHORIZED, asks).into_response();
                }
            }
        };
        let message: Value = serde_json::from_slice(body).unwrap();
        let method = message["method"].as_str().unwrap();
        if self.has("older") {
            match method {
                "initialize" => {
                    self.count += 1;
                    let session = format!("session-{}", self.count);
                    self.sessions.insert(session.clone());
                    let result = json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                                         "serverInfo": { "name": "old", "version": "1" } });
                    let mut hello =
                        answer(200, &json!({ "jsonrpc": "2.0", "id": 1, "result": result }));
                    let session = session.parse().unwrap();
                    hello.headers_mut().insert("mcp-session-id", session);
                    return hello;
                }
                _ if text("mcp-session-id").is_empty() => {
                    return answer(400, &json!({ "error": "no session" }));
                }
                _ if !self.sessions.contains(&text("mcp-session-id")) => {
                    return answer(404, &json!({}));
                }
                "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
                _ => assert_eq!(text("mcp-protocol-version"), "2025-06-18"),
            }
        } else {
            assert_eq!(text("mcp-protocol-version"), CURRENT);
            assert_eq!(text("mcp-method"), method);
            let meta = &message["params"]["_meta"];
            assert_eq!(meta["io.modelcontextprotocol/protocolVersion"], CURRENT);
        }
        let result = match method {
            "tools/list" if self.has("endless tools") => {
                self.count += 1;
                let tools: Vec<Value> = (0..40)
                    .map(|n| tool(&format!("t{}-{n}", self.count), "x", &[]))
                    .collect();
                json!({ "tools": tools, "nextCursor": "more" })
            }
            "tools/list" => json!({ "tools": self.tools }),
            "tools/call" => {
                let params = &message["params"];
                let name = params["name"].as_str().unwrap().to_owned();
                self.calls.push(Called {
                    who,
                    tool: name.clone(),
                    arguments: params["arguments"].clone(),
                    headers: headers.clone(),
                });
                if self.has("redirected call") {
                    let to = [(header::LOCATION, "/elsewhere")];
                    return (StatusCode::TEMPORARY_REDIRECT, to).into_response();
                }
                if self.has("huge result") {
                    return answer(200, &json!({ "a": "x".repeat(3 * 1024 * 1024) }));
                }
                if self.has("broken call") {
                    // The words of the protocol itself, with a name cut by
                    // characters that nobody sees.
                    let error = json!({ "code": -32000,
                        "message": "No file hun\u{200b}ter-7 for Zo\u{200b}é Leb\u{200b}run" });
                    return answer(200, &json!({ "jsonrpc": "2.0", "id": 1, "error": error }));
                }
                if self.has("asks more") {
                    json!({ "resultType": "input_required", "inputRequests": {} })
                } else if name == "read_file" {
                    let wanted = params["arguments"]["name"].as_str().unwrap_or_default();
                    match self.files.get(wanted) {
                        Some(text) => json!({ "content": [{ "type": "text", "text": text }] }),
                        None => json!({ "isError": true, "content": [
                            { "type": "text", "text": format!("No file {wanted} for Max Morel") }
                        ] }),
                    }
                } else {
                    json!({ "content": [{ "type": "text", "text": "Sent." }] })
                }
            }
            other => panic!("{other}"),
        };
        let whole = json!({ "jsonrpc": "2.0", "id": 1, "result": result });
        if self.has("events") {
            let progress = json!({ "jsonrpc": "2.0", "method": "notifications/progress" });
            let body =
                format!(": hello\r\n\r\ndata: {progress}\r\n\r\nevent: message\ndata: {whole}\n\n");
            return ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response();
        }
        answer(200, &whole)
    }
}
