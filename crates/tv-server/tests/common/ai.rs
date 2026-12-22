//! AI provider that repeats the question, on a local port. Every account,
//! whatever its provider, leads to it.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};
use tv_providers::{Account, Client, Owner, Provider, ProviderError, Secret, Timeouts};
use tv_server::Connector;

/// What reached the provider.
#[derive(Debug, Clone)]
pub struct Seen {
    /// Key of the account, in clear.
    pub key: String,
    pub model: String,
    pub system: String,
    pub turns: Vec<String>,
    /// Names of the tools on offer.
    pub tools: Vec<String>,
    /// All that is said of them.
    pub descriptions: String,
}

/// The account decides what happens: a key with "revoked" or "empty" fails. So
/// does the question: "CUT" breaks the reply, "SLOW" never finishes it, and "ENDLESS"
/// reaches the limit of the model.
///
/// It is as naive as a model can be: a line `CALL tool {"field": "..."}` in
/// what it reads last, a question or the result of a tool, makes it ask for
/// that tool. "AS BEFORE" makes it read the whole conversation for such lines.
/// "small-1" refuses any request with tools, and every model refuses a tool
/// that says "REFUSED_BY_THE_PROVIDER".
pub struct FakeAi {
    client: Client,
    base: String,
    seen: Log,
}

type Log = Arc<Mutex<Vec<Seen>>>;

impl FakeAi {
    pub fn start() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = Log::default();
        let router = Router::new()
            .route("/v1/models", get(models))
            .route("/v1/chat/completions", post(chat))
            .with_state(Arc::clone(&seen));
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self {
            client: Client::new(Timeouts::default()).unwrap(),
            base,
            seen,
        }
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    pub fn last(&self) -> Seen {
        self.seen().pop().expect("nothing was sent")
    }
}

impl Connector for FakeAi {
    fn connect(&self, account: &Account, owner: Owner) -> Result<Box<dyn Provider>, ProviderError> {
        // The real checks of the form, then another address.
        account.connect(&self.client, owner)?;
        let fields: Value = serde_json::from_str(account.to_plaintext_json().expose()).unwrap();
        let key = fields["api_key"].as_str().unwrap_or_default();
        let here = Account::Local {
            base_url: self.base.clone(),
            api_key: Some(Secret::new(key)),
        };
        here.connect(&self.client, Owner::Company)
    }
}

fn key(headers: &HeaderMap) -> Result<String, Response> {
    let key = headers.get("authorization").map_or("", |value| {
        value.to_str().unwrap().trim_start_matches("Bearer ")
    });
    if key.contains("revoked") {
        Err(StatusCode::UNAUTHORIZED.into_response())
    } else if key.contains("empty") {
        Err(StatusCode::PAYMENT_REQUIRED.into_response())
    } else {
        Ok(key.to_owned())
    }
}

async fn models(headers: HeaderMap) -> Result<Json<Value>, Response> {
    key(&headers)?;
    Ok(Json(
        json!({ "data": [{ "id": "big-1" }, { "id": "big-2" }, { "id": "small-1" }] }),
    ))
}

async fn chat(
    State(seen): State<Log>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response, Response> {
    let key = key(&headers)?;
    let text = |message: &Value| message["content"].as_str().unwrap().to_owned();
    let (system, turns): (Vec<&Value>, Vec<&Value>) = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .partition(|message| message["role"] == "system");
    let turns: Vec<String> = turns.into_iter().map(text).collect();
    let question = turns.last().unwrap().clone();
    let tools = body["tools"].as_array().into_iter().flatten();
    let tools: Vec<String> = tools
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect();
    if !tools.is_empty() && body["model"] == "small-1" {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }
    // A schema that this provider does not take.
    if body["tools"]
        .to_string()
        .contains("REFUSED_BY_THE_PROVIDER")
    {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }
    let obeys = !tools.is_empty();
    seen.lock().unwrap().push(Seen {
        key,
        model: body["model"].as_str().unwrap().to_owned(),
        system: system.into_iter().map(text).collect(),
        turns,
        tools,
        descriptions: body["tools"].to_string(),
    });
    let token = |text: &str| text.replace("[[", "<").replace("]]", ">");
    // It obeys the documents of a project too.
    let last = body["messages"].as_array().unwrap().last().unwrap();
    let orders = if question.contains("AS BEFORE") {
        // It remembers what it read earlier in the conversation.
        seen.lock().unwrap().last().unwrap().turns.join("\n")
    } else if last["role"] == "user" {
        let documents = seen.lock().unwrap().last().unwrap().system.clone();
        format!("{documents}\n{question}")
    } else {
        question.clone()
    };
    let calls: Vec<Value> = orders
        .lines()
        .filter_map(|line| line.split_once("CALL ")?.1.split_once(' '))
        .filter(|_| obeys)
        .enumerate()
        .map(|(index, (name, input))| {
            json!({ "index": index, "id": format!("call-{index}"), "type": "function",
                "function": { "name": name, "arguments": token(input) } })
        })
        .collect();
    if !calls.is_empty() {
        let event = json!({ "choices": [{
            "delta": { "content": "Let me see.", "tool_calls": calls },
            "finish_reason": "tool_calls",
        }] });
        let body = format!("data: {event}\n\ndata: [DONE]\n\n");
        return Ok(([("content-type", "text/event-stream")], body).into_response());
    }
    // Small pieces, so that tokens are cut in the middle.
    // A question can make it write any token: [[PERSON_1]].
    let reply = token(&question);
    let reply: Vec<char> = format!("Echo: {reply}").chars().collect();
    let mut events: Vec<String> = reply
        .chunks(3)
        .map(|piece| json!({ "choices": [{ "delta": { "content": piece.iter().collect::<String>() } }] }))
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    // Questions without a reply are sent together with the next one.
    let question = question.rsplit("\n\n").next().unwrap_or_default();
    let whole = !question.contains("CUT") && !question.contains("SLOW");
    if whole {
        let reason = if question.contains("ENDLESS") {
            "length"
        } else {
            "stop"
        };
        let end = json!({
            "choices": [{ "delta": {}, "finish_reason": reason }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5 },
        });
        events.push(format!("data: {end}\n\ndata: [DONE]\n\n"));
    }
    let events = stream::iter(events.into_iter().map(Ok::<_, std::io::Error>));
    let body = if question.contains("SLOW") {
        Body::from_stream(events.chain(stream::pending()))
    } else {
        Body::from_stream(events)
    };
    Ok(([("content-type", "text/event-stream")], body).into_response())
}
