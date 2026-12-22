//! GitHub Copilot, billed to an organisation.
//!
//! GitHub has no HTTP API for this: the supported way is its Copilot runtime,
//! which an administrator runs next to this server. Requests are authorised by
//! a GitHub App installed on the organisation, never by someone's seat.

mod rpc;

use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::stream::{self, StreamExt};
use reqwest::header::{ACCEPT, AUTHORIZATION};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::http::{bearer, AccessToken, Client};
use crate::jwt::{sign_rs256, unix_now};
use crate::{
    secret, ChatEvent, ChatRequest, ChatStream, FinishReason, Model, Provider, ProviderError,
    ProviderKind, Role, Secret, UpstreamAuth, Usage,
};
use rpc::{Address, Connection};

const GITHUB: &str = "https://api.github.com";
const PROTOCOL_VERSION: u64 = 4;
/// GitHub's fixed lifetime for installation tokens.
const TOKEN_LIFETIME: Duration = Duration::from_secs(3600);
/// Without a system prompt, the runtime would use the one of a coding agent.
const NEUTRAL_PROMPT: &str = "You are a helpful assistant.";
const CLEAN_UP: Duration = Duration::from_secs(5);

/// A GitHub App and the organisation it is installed on.
#[derive(Clone)]
pub(crate) struct App {
    pub(crate) id: String,
    pub(crate) installation: String,
    pub(crate) private_key: Secret,
}

pub(crate) struct Copilot {
    client: Client,
    github: String,
    runtime: Address,
    runtime_token: Option<Secret>,
    app: App,
}

impl Copilot {
    pub(crate) fn new(
        client: Client,
        runtime: &str,
        runtime_token: Option<Secret>,
        app: App,
    ) -> Result<Self, ProviderError> {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if app.id.is_empty() || !digits(&app.installation) {
            return Err(ProviderError::InvalidAccount(
                "the GitHub App or installation id is not valid",
            ));
        }
        Ok(Self {
            client,
            github: GITHUB.to_owned(),
            runtime: Address::parse(runtime)?,
            runtime_token,
            app,
        })
    }

    fn identity(&self) -> [&str; 4] {
        let app = &self.app;
        [
            "copilot",
            &app.id,
            &app.installation,
            app.private_key.expose(),
        ]
    }

    async fn token(&self) -> Result<Secret, ProviderError> {
        let renew = || self.sign_in();
        self.client.token(&self.identity(), renew).await
    }

    async fn sign_in(&self) -> Result<AccessToken, ProviderError> {
        #[derive(Deserialize)]
        struct Token {
            #[serde(deserialize_with = "secret::read")]
            token: Secret,
        }
        // GitHub advises a start in the past, in case clocks differ, and
        // refuses more than ten minutes.
        let now = unix_now();
        let claims = json!({"iss": self.app.id, "iat": now - 60, "exp": now + 540});
        let assertion = sign_rs256(&claims, None, &self.app.private_key)?;
        let url = format!(
            "{}/app/installations/{}/access_tokens",
            self.github, self.app.installation
        );
        let request = self
            .client
            .cloud()
            .post(url)
            .header(AUTHORIZATION, bearer(&assertion)?)
            .header(ACCEPT, "application/vnd.github+json")
            .json(&json!({"permissions": {"organization_copilot_requests": "read"}}));
        let token: Token = match self.client.json(request, &[assertion.expose()]).await {
            Err(ProviderError::ModelNotFound) => {
                return Err(ProviderError::InvalidAccount(
                    "the GitHub App has no such installation",
                ));
            }
            // The app was not granted the permission.
            Err(ProviderError::Rejected { status: 422, .. }) => {
                return Err(ProviderError::PermissionDenied);
            }
            reply => reply?,
        };
        Ok(AccessToken {
            value: token.token,
            expires: Instant::now() + TOKEN_LIFETIME,
        })
    }

    async fn open(&self, token: &Secret) -> Result<Connection, ProviderError> {
        let secrets = std::iter::once(token).chain(&self.runtime_token);
        let opening = Connection::open(&self.runtime, secrets.cloned().collect());
        let mut connection = tokio::time::timeout(self.client.timeouts().connect, opening)
            .await
            .map_err(|_| ProviderError::Unreachable)??;
        let token = self.runtime_token.as_ref().map(Secret::expose);
        let call = connection.call("connect", json!({"token": token}));
        let hello = self.short(call).await?;
        if hello["protocolVersion"] != PROTOCOL_VERSION {
            return Err(ProviderError::Protocol(
                "this version of the Copilot runtime is not supported",
            ));
        }
        Ok(connection)
    }

    async fn short<T>(
        &self,
        call: impl std::future::Future<Output = Result<T, ProviderError>>,
    ) -> Result<T, ProviderError> {
        tokio::time::timeout(self.client.timeouts().short_call, call)
            .await
            .map_err(|_| ProviderError::Timeout)?
    }

    fn forget_if_refused<T>(&self, result: Result<T, ProviderError>) -> Result<T, ProviderError> {
        if matches!(result, Err(ProviderError::InvalidCredentials)) {
            self.client.forget_token(&self.identity());
        }
        result
    }
}

#[async_trait]
impl Provider for Copilot {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Copilot
    }

    fn base_url(&self) -> Option<&str> {
        None
    }

    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        Err(ProviderError::InvalidRequest(
            "GitHub Copilot cannot serve coding tools through the gateway",
        ))
    }

    async fn verify(&self) -> Result<(), ProviderError> {
        self.client.forget_token(&self.identity());
        if self.list_models().await?.is_empty() {
            return Err(ProviderError::PermissionDenied);
        }
        Ok(())
    }

    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        #[derive(Deserialize)]
        struct Listing {
            models: Vec<Listed>,
        }
        #[derive(Deserialize)]
        struct Listed {
            id: String,
            name: Option<String>,
            policy: Option<Policy>,
        }
        #[derive(Deserialize)]
        struct Policy {
            state: String,
        }
        let token = self.token().await?;
        let mut connection = self.open(&token).await?;
        let call = connection.call("models.list", json!({"gitHubToken": token.expose()}));
        let listing = self.short(call).await;
        let listing: Listing = serde_json::from_value(self.forget_if_refused(listing)?)
            .map_err(|_| ProviderError::Protocol("the model list cannot be read"))?;
        let allowed = |m: &Listed| m.policy.as_ref().is_none_or(|p| p.state != "disabled");
        let models = listing.models.into_iter().filter(allowed);
        Ok(models.map(|m| Model::new(m.id, m.name)).collect())
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        let token = self.token().await?;
        let chat = Chat {
            connection: self.open(&token).await?,
            session: new_session_id()?,
            timeouts: self.client.timeouts(),
        };
        let (sender, receiver) = mpsc::channel(16);
        // A task of its own, so that the session is also deleted from the
        // runtime when the reader goes away.
        tokio::spawn(chat.run(request, token, sender));
        let mut events = stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|event| (event, receiver))
        })
        .boxed();
        let first = events.next().await.ok_or(ProviderError::Interrupted)?;
        let first = self.forget_if_refused(first)?;
        Ok(stream::once(async { Ok(first) }).chain(events).boxed())
    }
}

type Events = mpsc::Sender<Result<ChatEvent, ProviderError>>;

struct Chat {
    connection: Connection,
    session: String,
    timeouts: crate::Timeouts,
}

impl Chat {
    async fn run(mut self, request: ChatRequest, token: Secret, events: Events) {
        let limit = self.timeouts.short_call;
        let setup = tokio::time::timeout(limit, self.start(&request, &token)).await;
        let result = match setup {
            Ok(Ok(())) => tokio::select! {
                result = self.reply(&events) => result,
                () = events.closed() => Err(ProviderError::Interrupted),
            },
            Ok(Err(error)) => Err(error),
            Err(_) => Err(ProviderError::Timeout),
        };
        let unfinished = result.is_err();
        // Fails only when the reader is gone.
        let _ = events.send(result).await;
        drop(events);
        self.clean_up(unfinished).await;
    }

    /// Opens a session without tools, memory or telemetry and sends the
    /// conversation. The settings are those of the "empty" mode of GitHub's
    /// SDK, meant for servers with several users.
    async fn start(&mut self, request: &ChatRequest, token: &Secret) -> Result<(), ProviderError> {
        let system = request
            .system
            .as_ref()
            .map_or(NEUTRAL_PROMPT, |s| s.as_str());
        let create = json!({
            "sessionId": self.session,
            "model": request.model,
            "clientName": "tokenveil",
            "systemMessage": {"mode": "replace", "content": system},
            "inference": {},
            "policy": {},
            "events": {"streaming": true, "includeSubAgentStreamingEvents": false},
            "interaction": {
                "requestUserInput": false,
                "requestExitPlanMode": false,
                "requestAutoModeSwitch": false,
                "requestElicitation": false,
            },
            "tools": {"availableTools": []},
            "canvases": {},
            "extensions": {"enabled": false},
            "agents": {"localDiscoveryOnly": true},
            "mcp": {
                "envValueMode": "direct",
                "enableApps": false,
                "oauthTokenStorage": "in-memory",
            },
            "state": {
                "embeddingCacheStorage": "in-memory",
                "skipEmbeddingRetrieval": true,
                "enableCrossSessionStore": false,
                "memory": {"enabled": false},
            },
            "enableConfigDiscovery": false,
            "filesystem": {},
            "instructions": {"onDemandDiscovery": false},
            "hooks": {"enableRepositoryHooks": false, "hasHandlers": false},
            "git": {"enableHostGitOperations": false},
            "skills": {"enabled": false},
            "permissions": {"request": false},
            "github": {"token": token.expose(), "telemetryEnabled": false},
            "plugins": {},
            "execution": {},
            "experiments": {"enableExperimentalMode": false},
        });
        self.connection.call("session.create", create).await?;
        let options = json!({
            "sessionId": self.session,
            "instructions": {"skipCustomInstructions": true},
            "agents": {"localDiscoveryOnly": true},
            "git": {"coauthorEnabled": false},
            "tools": {"manageScheduleEnabled": false},
            "plugins": {"installed": []},
            "skills": {"includedBuiltinSkills": []},
        });
        self.connection
            .call("session.options.update", options)
            .await?;
        let send = json!({"sessionId": self.session, "prompt": prompt(request)});
        self.connection.call("session.send", send).await?;
        Ok(())
    }

    /// Forwards the text and returns the final event.
    async fn reply(&mut self, events: &Events) -> Result<ChatEvent, ProviderError> {
        let mut progress = Progress::default();
        loop {
            let wait = if progress.message.is_some() {
                self.timeouts.idle
            } else {
                self.timeouts.first_byte
            };
            let params = tokio::time::timeout(wait, self.connection.event())
                .await
                .map_err(|_| ProviderError::Timeout)??;
            let event = &params["event"];
            if params["sessionId"] != self.session.as_str() || !event["agentId"].is_null() {
                continue;
            }
            match progress.read(event)? {
                Step::Nothing => {}
                Step::Text(text) => {
                    if events.send(Ok(ChatEvent::Text(text))).await.is_err() {
                        return Err(ProviderError::Interrupted);
                    }
                }
                Step::Failed => return Err(self.connection.error(&event["data"])),
                Step::Done => {
                    return Ok(ChatEvent::Done {
                        reason: progress.reason.unwrap_or(FinishReason::Complete),
                        usage: progress.usage,
                    });
                }
            }
        }
    }

    /// The runtime keeps sessions on its disk until they are deleted.
    async fn clean_up(mut self, unfinished: bool) {
        let session = json!({"sessionId": self.session});
        let calls = async {
            if unfinished {
                // Stops a reply nobody will read. Refused when none is running.
                let _ = self.connection.call("session.abort", session.clone()).await;
            }
            self.connection.call("session.delete", session).await
        };
        // Nobody is left to tell about a failure, and the runtime has its own
        // expiry for idle sessions.
        let _ = tokio::time::timeout(CLEAN_UP, calls).await;
    }
}

enum Step {
    Nothing,
    Text(String),
    Failed,
    Done,
}

#[derive(Default)]
struct Progress {
    /// The message whose text was forwarded.
    message: Option<String>,
    reason: Option<FinishReason>,
    usage: Option<Usage>,
}

impl Progress {
    fn read(&mut self, event: &Value) -> Result<Step, ProviderError> {
        let data = &event["data"];
        let step = match event["type"].as_str().unwrap_or_default() {
            "assistant.message_delta" => self.text(data, "deltaContent", true)?,
            // Repeats the whole text, for models that do not stream.
            "assistant.message" => self.text(data, "content", false)?,
            "assistant.usage" => {
                self.count(data);
                Step::Nothing
            }
            "session.error" => Step::Failed,
            "session.idle" if data["aborted"] == true => return Err(ProviderError::Interrupted),
            "session.idle" => Step::Done,
            _ => Step::Nothing,
        };
        Ok(step)
    }

    fn text(&mut self, data: &Value, key: &str, delta: bool) -> Result<Step, ProviderError> {
        let id = data["messageId"].as_str().unwrap_or_default();
        let text = data[key].as_str().unwrap_or_default();
        if text.is_empty() {
            return Ok(Step::Nothing);
        }
        match &self.message {
            Some(known) if known == id && !delta => return Ok(Step::Nothing),
            // The runtime started over. The text already shown would have to
            // be taken back.
            Some(known) if known != id => return Err(ProviderError::Interrupted),
            _ => self.message = Some(id.to_owned()),
        }
        Ok(Step::Text(text.to_owned()))
    }

    fn count(&mut self, data: &Value) {
        let number = |key: &str| data[key].as_u64().unwrap_or(0);
        let usage = self.usage.get_or_insert_default();
        usage.input += number("inputTokens");
        usage.output += number("outputTokens");
        usage.cached += number("cacheReadTokens");
        self.reason = match data["finishReason"].as_str() {
            _ if data["contentFilterTriggered"] == true => Some(FinishReason::Refused),
            Some("content_filter") => Some(FinishReason::Refused),
            Some("length") => Some(FinishReason::Length),
            _ => None,
        };
    }
}

/// The protocol takes one message. Earlier turns are quoted in front of it, as
/// JSON so that their text cannot pass for another turn.
fn prompt(request: &ChatRequest) -> String {
    let Some((last, earlier)) = request.turns.split_last() else {
        return String::new();
    };
    if earlier.is_empty() {
        return last.text.as_str().to_owned();
    }
    let mut prompt = String::from("The conversation so far, one JSON object per message:\n");
    for turn in earlier {
        let role = match turn.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        let line = json!({"role": role, "text": turn.text.as_str()});
        prompt.push_str(&format!("{line}\n"));
    }
    prompt.push_str("\nReply to the user's next message:\n\n");
    prompt.push_str(last.text.as_str());
    prompt
}

/// Interprets the error of a call or of a session.
fn runtime_error(error: &Value, secrets: &[&str]) -> ProviderError {
    let data = error.get("data").unwrap_or(error);
    let named = |names: &[&str]| {
        ["errorType", "errorCode"]
            .iter()
            .any(|key| data[*key].as_str().is_some_and(|v| names.contains(&v)))
    };
    if named(&["authentication", "no_account"]) {
        return ProviderError::InvalidCredentials;
    }
    if named(&["authorization"]) {
        return ProviderError::PermissionDenied;
    }
    if named(&["quota", "session_limits"]) {
        return ProviderError::NoCredit;
    }
    if named(&["rate_limit", "rate_limited"]) {
        return ProviderError::RateLimited { retry_after: None };
    }
    if named(&["context_limit", "static_context_blocked"]) {
        return ProviderError::TooLong;
    }
    let status = data["statusCode"].as_u64();
    let status = status.and_then(|s| u16::try_from(s).ok()).unwrap_or(400);
    let body = json!({"message": error["message"]}).to_string();
    ProviderError::from_reply(status, None, None, body.as_bytes(), secrets)
}

fn new_session_id() -> Result<String, ProviderError> {
    let mut random = [0; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| ProviderError::Protocol("no source of randomness"))?;
    let id = random.iter().map(|byte| format!("{byte:02x}"));
    Ok(format!("tokenveil-{}", id.collect::<String>()))
}

#[cfg(test)]
mod tests;
