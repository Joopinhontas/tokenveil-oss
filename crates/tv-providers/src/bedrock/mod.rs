//! Amazon Bedrock, through the Converse API and without the AWS SDK.

mod eventstream;
mod sigv4;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde_json::{json, Value};

use self::eventstream::EventStreamDecoder;
use self::sigv4::{encode, query_string, xml_value, AwsKeys, AwsSigner};
use crate::http::{authenticate, AccessToken, Client};
use crate::stream::{chat_stream, Reply};
use crate::vertex::parse_region;
use crate::{
    secret, ChatRequest, ChatStream, FinishReason, Model, Provider, ProviderError, ProviderKind,
    Role, Secret, Turn, UpstreamAuth, Usage,
};

const ROLE_SECONDS: u64 = 3600;

/// How to prove who is calling.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum BedrockAuth {
    /// Keys of an IAM user, used directly or to assume a role. With a role,
    /// requests carry temporary keys renewed every hour.
    Keys {
        #[serde(deserialize_with = "secret::read")]
        aws_access_key: Secret,
        #[serde(deserialize_with = "secret::read")]
        aws_secret_key: Secret,
        #[serde(default)]
        aws_role_arn: Option<String>,
        /// Asked by the role's trust policy when it belongs to another company.
        #[serde(default)]
        aws_external_id: Option<String>,
    },
    /// A Bedrock API key.
    ApiKey {
        #[serde(deserialize_with = "secret::read")]
        api_key: Secret,
    },
}

pub(crate) struct Bedrock {
    client: Client,
    region: String,
    auth: BedrockAuth,
    hosts: Hosts,
}

/// Addresses of the three services, without a final slash.
struct Hosts {
    chat: String,
    listing: String,
    roles: String,
}

impl Bedrock {
    pub(crate) fn new(
        client: Client,
        region: &str,
        auth: BedrockAuth,
    ) -> Result<Self, ProviderError> {
        let region = parse_region(region)?;
        let domain = if region.starts_with("cn-") {
            "amazonaws.com.cn"
        } else {
            "amazonaws.com"
        };
        Ok(Self {
            client,
            hosts: Hosts {
                chat: format!("https://bedrock-runtime.{region}.{domain}"),
                listing: format!("https://bedrock.{region}.{domain}"),
                roles: format!("https://sts.{region}.{domain}"),
            },
            region,
            auth,
        })
    }

    /// The keys to sign with: the account's own, or those of its role.
    async fn keys(&self) -> Result<AwsKeys, ProviderError> {
        let BedrockAuth::Keys {
            aws_access_key,
            aws_secret_key,
            aws_role_arn,
            aws_external_id,
        } = &self.auth
        else {
            return Err(ProviderError::InvalidCredentials);
        };
        let own = AwsKeys {
            access: aws_access_key.expose().to_owned(),
            secret: aws_secret_key.clone(),
            session: None,
        };
        let role = aws_role_arn.as_deref().map(str::trim);
        let Some(role) = role.filter(|r| !r.is_empty()) else {
            return Ok(own);
        };
        let external_id = aws_external_id.as_deref().filter(|id| !id.is_empty());
        let renew = || self.assume_role(&own, role, external_id);
        let token = self.client.token(&self.identity(), renew).await?;
        // See `assume_role` for the layout.
        let mut parts = token.expose().splitn(3, '\n').map(str::to_owned);
        match (parts.next(), parts.next(), parts.next()) {
            (Some(access), Some(secret), Some(session)) => Ok(AwsKeys {
                access,
                secret: Secret::new(secret),
                session: Some(Secret::new(session)),
            }),
            _ => Err(ProviderError::InvalidCredentials),
        }
    }

    fn identity(&self) -> Vec<&str> {
        match &self.auth {
            BedrockAuth::ApiKey { .. } => vec![],
            BedrockAuth::Keys {
                aws_access_key,
                aws_secret_key,
                aws_role_arn,
                aws_external_id,
            } => vec![
                "sts",
                &self.region,
                aws_access_key.expose(),
                aws_secret_key.expose(),
                aws_role_arn.as_deref().unwrap_or_default(),
                aws_external_id.as_deref().unwrap_or_default(),
            ],
        }
    }

    async fn assume_role(
        &self,
        keys: &AwsKeys,
        role: &str,
        external_id: Option<&str>,
    ) -> Result<AccessToken, ProviderError> {
        let duration = ROLE_SECONDS.to_string();
        let mut form = vec![
            ("Action", "AssumeRole"),
            ("Version", "2011-06-15"),
            ("RoleArn", role),
            ("RoleSessionName", "tokenveil"),
            ("DurationSeconds", &duration),
        ];
        form.extend(external_id.map(|id| ("ExternalId", id)));
        let request = self
            .client
            .cloud()
            .post(format!("{}/", self.hosts.roles))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(query_string(&form));
        let request = authenticate(request, &self.signer(keys.clone(), "sts"))?;
        let reply = self.client.bytes(request, &[]).await?;
        let reply = String::from_utf8_lossy(&reply);
        let field = |tag| xml_value(&reply, tag);
        // Three values in one secret, so that every token is kept the same way.
        let value = Secret::new(format!(
            "{}\n{}\n{}",
            field("AccessKeyId")?,
            field("SecretAccessKey")?,
            field("SessionToken")?
        ));
        Ok(AccessToken {
            value,
            expires: Instant::now() + Duration::from_secs(ROLE_SECONDS),
        })
    }

    fn signer(&self, keys: AwsKeys, service: &'static str) -> UpstreamAuth {
        UpstreamAuth::Signed(Arc::new(AwsSigner {
            keys,
            region: self.region.clone(),
            service,
        }))
    }

    async fn converse(&self, model: &str, body: Value) -> Result<ChatStream, ProviderError> {
        let url = format!(
            "{}/model/{}/converse-stream",
            self.hosts.chat,
            encode(model)
        );
        let auth = self.upstream_auth().await?;
        let request = self.client.cloud().post(url).json(&body);
        let content_type = "application/vnd.amazon.eventstream";
        let response = match self.client.stream(request, content_type, &auth).await {
            Err(ProviderError::InvalidCredentials) => {
                self.client.forget_token(&self.identity());
                return Err(ProviderError::InvalidCredentials);
            }
            response => response?,
        };
        let decoder = EventStreamDecoder::new(read_event);
        Ok(chat_stream(response, decoder, self.client.timeouts().idle))
    }

    async fn list<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, ProviderError> {
        let url = format!("{}{path}?{}", self.hosts.listing, query_string(query));
        let auth = self.upstream_auth().await?;
        let request = self.client.cloud().get(url);
        self.client.json_as(request, &auth).await
    }

    /// A model to try the account with, kept in the region's own geography.
    fn usual_model(&self) -> String {
        let area = ["eu", "us"]
            .into_iter()
            .find(|a| self.region.starts_with(a));
        let area = area.unwrap_or("global");
        format!("{area}.anthropic.claude-haiku-5-5")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundationModels {
    model_summaries: Vec<FoundationModel>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundationModel {
    model_id: String,
    model_name: Option<String>,
    provider_name: Option<String>,
    #[serde(default)]
    response_streaming_supported: bool,
    model_lifecycle: Option<Lifecycle>,
}

#[derive(Deserialize)]
struct Lifecycle {
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profiles {
    inference_profile_summaries: Vec<Profile>,
    next_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    inference_profile_id: String,
    inference_profile_name: Option<String>,
    status: String,
}

#[async_trait]
impl Provider for Bedrock {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Bedrock
    }

    fn base_url(&self) -> Option<&str> {
        Some(&self.hosts.chat)
    }

    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        if let BedrockAuth::ApiKey { api_key } = &self.auth {
            return Ok(UpstreamAuth::Bearer(api_key.clone()));
        }
        Ok(self.signer(self.keys().await?, "bedrock"))
    }

    async fn verify(&self) -> Result<(), ProviderError> {
        self.client.forget_token(&self.identity());
        match self.list_models().await {
            // Usual when the account may only chat: try that.
            Err(ProviderError::PermissionDenied) => {
                let model = self.usual_model();
                let mut body = converse_body(&ChatRequest::ping(&model));
                body["inferenceConfig"] = json!({"maxTokens": 16});
                match self.converse(&model, body).await {
                    Ok(_) | Err(ProviderError::ModelNotFound) => Ok(()),
                    Err(error) => Err(error),
                }
            }
            listing => listing.map(drop),
        }
    }

    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        let query = [
            ("byOutputModality", "TEXT"),
            ("byInferenceType", "ON_DEMAND"),
        ];
        let listing: FoundationModels = self.list("/foundation-models", &query).await?;
        let direct = listing.model_summaries.into_iter().filter(|m| {
            m.response_streaming_supported
                && m.model_lifecycle
                    .as_ref()
                    .is_none_or(|l| l.status == "ACTIVE")
        });
        let mut models: Vec<Model> = direct
            .map(|m| {
                let label = match (m.provider_name, m.model_name) {
                    (Some(maker), Some(name)) => Some(format!("{maker} {name}")),
                    (_, name) => name,
                };
                Model::new(m.model_id, label)
            })
            .collect();

        // Recent models are only reachable through an inference profile.
        let mut page: Option<String> = None;
        // A bound, in case the service keeps returning a next page.
        for _ in 0..20 {
            let mut query = vec![("maxResults", "1000"), ("typeEquals", "SYSTEM_DEFINED")];
            query.extend(page.as_deref().map(|p| ("nextToken", p)));
            let listing: Profiles = self.list("/inference-profiles", &query).await?;
            models.extend(
                listing
                    .inference_profile_summaries
                    .into_iter()
                    .filter(|p| p.status == "ACTIVE" && !p.inference_profile_id.contains("embed"))
                    .map(|p| Model::new(p.inference_profile_id, p.inference_profile_name)),
            );
            page = listing.next_token;
            if page.is_none() {
                break;
            }
        }
        let mut seen = HashSet::new();
        models.retain(|m| seen.insert(m.id.clone()));
        Ok(models)
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        let body = converse_body(&request);
        self.converse(&request.model, body).await
    }
}

fn converse_body(request: &ChatRequest) -> Value {
    let turns = request.turns.iter().map(|turn| {
        let role = match turn.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        json!({"role": role, "content": content(turn)})
    });
    let mut body = json!({"messages": turns.collect::<Vec<_>>()});
    if let Some(system) = &request.system {
        body["system"] = json!([{"text": system.as_str()}]);
    }
    if !request.tools.is_empty() {
        let tools = request.tools.iter().map(|tool| {
            json!({"toolSpec": {"name": tool.name, "description": tool.description.as_str(),
                "inputSchema": {"json": tool.input}}})
        });
        body["toolConfig"] = json!({"tools": tools.collect::<Vec<_>>()});
    }
    body
}

fn content(turn: &Turn) -> Vec<Value> {
    if !turn.trace.0.is_empty() {
        return turn.trace.0.clone();
    }
    let mut parts: Vec<Value> = turn
        .answers
        .iter()
        .map(|answer| {
            let status = if answer.failed { "error" } else { "success" };
            json!({"toolResult": {"toolUseId": answer.id, "status": status,
                "content": [{"text": answer.text.as_str()}]}})
        })
        .collect();
    if turn.says_something() {
        parts.push(json!({"text": turn.text.as_str()}));
    }
    parts.extend(turn.calls.iter().map(|call| {
        let input: Value = serde_json::from_str(&call.input).unwrap_or_else(|_| json!({}));
        json!({"toolUse": {"toolUseId": call.id, "name": call.name, "input": input}})
    }));
    parts
}

/// Adds a piece to the part it belongs to, kept to be sent back.
fn read_delta(data: &Value, reply: &mut Reply) -> Result<(), ProviderError> {
    let place = data["contentBlockIndex"].as_u64().unwrap_or_default();
    let delta = &data["delta"];
    if let Some(text) = delta["text"].as_str() {
        reply.text(text);
    }
    // A text or a reasoning has no opening event.
    if reply.block(place).is_none() {
        let empty = match delta {
            _ if delta["reasoningContent"]["redactedContent"].is_string() => {
                json!({"reasoningContent": {"redactedContent": ""}})
            }
            _ if delta["reasoningContent"].is_object() => {
                json!({"reasoningContent": {"reasoningText": {"text": ""}}})
            }
            _ => json!({"text": ""}),
        };
        reply.open_block(place, empty)?;
    }
    let Some(block) = reply.block(place) else {
        return Ok(());
    };
    if let Some(piece) = delta["toolUse"]["input"].as_str() {
        block.json.push_str(piece);
    }
    for (from, to) in [
        ("/text", "/text"),
        (
            "/reasoningContent/text",
            "/reasoningContent/reasoningText/text",
        ),
        (
            "/reasoningContent/redactedContent",
            "/reasoningContent/redactedContent",
        ),
    ] {
        let piece = delta.pointer(from).and_then(Value::as_str);
        if let (Some(piece), Some(Value::String(text))) = (piece, block.value.pointer_mut(to)) {
            text.push_str(piece);
        }
    }
    if let Some(signature) = delta["reasoningContent"]["signature"].as_str() {
        block.value["reasoningContent"]["reasoningText"]["signature"] = json!(signature);
    }
    Ok(())
}

/// A part is whole: what the model asks for can be read.
fn close_block(place: u64, reply: &mut Reply) -> Result<(), ProviderError> {
    let Some(block) = reply.block(place) else {
        return Ok(());
    };
    if !block.value["toolUse"].is_object() {
        if block.value["text"]
            .as_str()
            .is_some_and(|t| t.trim().is_empty())
        {
            reply.drop_block(place);
        }
        return Ok(());
    }
    let input: Value = match block.json.as_str() {
        "" => json!({}),
        text => serde_json::from_str(text)
            .map_err(|_| ProviderError::Protocol("the input of a tool is not JSON"))?,
    };
    block.value["toolUse"]["input"] = input;
    let asked = block.value["toolUse"].clone();
    let call = reply.call(place)?;
    call.id = asked["toolUseId"].as_str().unwrap_or_default().to_owned();
    call.name = asked["name"].as_str().unwrap_or_default().to_owned();
    call.input = asked["input"].to_string();
    Ok(())
}

fn read_event(event: &Value, reply: &mut Reply) -> Result<(), ProviderError> {
    if let Some(opened) = event.get("contentBlockStart") {
        if let Some(tool) = opened["start"].get("toolUse") {
            let place = opened["contentBlockIndex"].as_u64().unwrap_or_default();
            reply.open_block(place, json!({"toolUse": tool}))?;
        }
    }
    if let Some(data) = event.get("contentBlockDelta") {
        read_delta(data, reply)?;
    }
    if let Some(closed) = event.get("contentBlockStop") {
        close_block(
            closed["contentBlockIndex"].as_u64().unwrap_or_default(),
            reply,
        )?;
    }
    match event["messageStop"]["stopReason"].as_str() {
        None => {}
        Some("end_turn" | "stop_sequence") => reply.stopped(FinishReason::Complete),
        Some("max_tokens" | "model_context_window_exceeded") => {
            reply.stopped(FinishReason::Length);
        }
        Some("tool_use") => reply.stopped(FinishReason::Tools),
        Some("guardrail_intervened" | "content_filtered") => reply.stopped(FinishReason::Refused),
        Some(_) => reply.stopped(FinishReason::Other),
    }
    let usage = &event["metadata"]["usage"];
    if usage.is_object() {
        let count = |key: &str| usage[key].as_u64().unwrap_or_default();
        // Bedrock leaves cached tokens out of `inputTokens`.
        let cached = count("cacheReadInputTokens");
        *reply.usage() = Usage {
            input: count("inputTokens") + cached + count("cacheWriteInputTokens"),
            output: count("outputTokens"),
            cached,
        };
        // Always the last event.
        reply.ended();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        answered, asked, client, collect, conversation, events, schema, with_a_tool, Canned, Mock,
    };
    use crate::ChatEvent;

    fn keys(role: Option<&str>) -> BedrockAuth {
        BedrockAuth::Keys {
            aws_access_key: Secret::new("AKIDTEST"),
            aws_secret_key: Secret::new("long-lived"),
            aws_role_arn: role.map(str::to_owned),
            aws_external_id: role.map(|_| "42".to_owned()),
        }
    }

    fn mocked(mock: &Mock, auth: BedrockAuth) -> Bedrock {
        let mut bedrock = Bedrock::new(client(), "eu-west-3", auth).unwrap();
        bedrock.hosts = Hosts {
            chat: mock.url.clone(),
            listing: mock.url.clone(),
            roles: mock.url.clone(),
        };
        bedrock
    }

    fn chat(messages: &[(&str, &str, &str)], cut: usize) -> Canned {
        let bytes: Vec<u8> = messages
            .iter()
            .flat_map(|(kind, name, payload)| eventstream::encode(kind, name, payload))
            .collect();
        let chunks = bytes.chunks(cut).map(<[u8]>::to_vec).collect();
        Canned::stream("application/vnd.amazon.eventstream", chunks)
    }

    const MESSAGES: [(&str, &str, &str); 6] = [
        ("event", "messageStart", r#"{"role":"assistant"}"#),
        (
            "event",
            "contentBlockDelta",
            r#"{"delta":{"reasoningContent":{"text":"hm"}}}"#,
        ),
        ("event", "contentBlockDelta", r#"{"delta":{"text":"Hel"}}"#),
        ("event", "contentBlockDelta", r#"{"delta":{"text":"lo"}}"#),
        ("event", "messageStop", r#"{"stopReason":"end_turn"}"#),
        (
            "event",
            "metadata",
            r#"{"usage":{"inputTokens":5,"outputTokens":2,"cacheReadInputTokens":7}}"#,
        ),
    ];

    #[test]
    fn hosts_follow_the_region() {
        let hosts = |region| Bedrock::new(client(), region, keys(None)).map(|b| b.hosts.chat);
        assert_eq!(
            hosts("eu-west-3").unwrap(),
            "https://bedrock-runtime.eu-west-3.amazonaws.com"
        );
        assert_eq!(
            hosts("cn-north-1").unwrap(),
            "https://bedrock-runtime.cn-north-1.amazonaws.com.cn"
        );
        assert!(hosts("evil.example/").is_err());
    }

    #[tokio::test]
    async fn a_signed_exchange() {
        let mock = Mock::start(vec![chat(&MESSAGES, 7)]).await;
        let bedrock = mocked(&mock, keys(None));
        let request = conversation("anthropic.claude-v1:0");
        let (text, end) = collect(bedrock.stream_chat(request).await).await;
        assert_eq!(text, "Hello");
        assert_eq!(
            end,
            Ok(ChatEvent::Done {
                reason: FinishReason::Complete,
                usage: Some(Usage {
                    input: 12,
                    output: 2,
                    cached: 7
                }),
            })
        );
        let request = &mock.requests()[0];
        assert_eq!(
            request.line,
            "POST /model/anthropic.claude-v1%3A0/converse-stream"
        );
        let signature = request.header("authorization");
        assert!(signature.contains("/eu-west-3/bedrock/aws4_request"));
        assert!(signature.contains("SignedHeaders=content-type;host;x-amz-date,"));
        assert_eq!(
            request.json()["messages"][0],
            json!({"role": "user", "content": [{"text": "Hello PERSON_1"}]})
        );
        assert_eq!(request.json()["system"], json!([{"text": "Be brief"}]));
    }

    #[tokio::test]
    async fn failures_inside_the_stream() {
        let throttled = ("exception", "throttlingException", r#"{"message":"slow"}"#);
        let mock = Mock::start(vec![
            chat(&[MESSAGES[2], throttled], 4096),
            chat(&MESSAGES[..4], 4096),
        ])
        .await;
        let bedrock = mocked(&mock, keys(None));
        let (text, end) = collect(bedrock.stream_chat(conversation("m")).await).await;
        assert_eq!(text, "Hel");
        let retry_after = None;
        assert_eq!(end, Err(ProviderError::RateLimited { retry_after }));
        let (_, end) = collect(bedrock.stream_chat(conversation("m")).await).await;
        assert_eq!(end, Err(ProviderError::Interrupted));
    }

    #[tokio::test]
    async fn a_role_gives_temporary_keys_once() {
        let role = "<AssumeRoleResponse><AssumeRoleResult><Credentials>\
            <AccessKeyId>ASIATEST</AccessKeyId><SecretAccessKey>short</SecretAccessKey>\
            <SessionToken>session==</SessionToken></Credentials></AssumeRoleResult>\
            </AssumeRoleResponse>";
        let mock = Mock::start(vec![
            Canned::json(200, role),
            chat(&MESSAGES, 4096),
            chat(&MESSAGES, 4096),
        ])
        .await;
        let bedrock = mocked(&mock, keys(Some("arn:aws:iam::1:role/chat")));
        for _ in 0..2 {
            let reply = bedrock.stream_chat(conversation("m")).await;
            assert!(collect(reply).await.1.is_ok());
        }
        let requests = mock.requests();
        assert!(requests[0].header("authorization").contains("/sts/"));
        assert_eq!(
            requests[0].body,
            "Action=AssumeRole&DurationSeconds=3600&ExternalId=42\
             &RoleArn=arn%3Aaws%3Aiam%3A%3A1%3Arole%2Fchat&RoleSessionName=tokenveil\
             &Version=2011-06-15"
        );
        assert_eq!(requests[2].header("x-amz-security-token"), "session==");
        assert!(requests[2].header("authorization").contains("ASIATEST/"));
    }

    #[tokio::test]
    async fn an_account_that_may_only_chat_is_valid() {
        let denied = r#"{"message":"not authorized to perform: bedrock:ListFoundationModels"}"#;
        let unknown = r#"{"message":"The security token included in the request is invalid."}"#;
        let mock = Mock::start(vec![
            Canned::json(403, denied).header("x-amzn-errortype", "AccessDeniedException:x"),
            chat(&MESSAGES, 4096),
            Canned::json(403, unknown).header("x-amzn-errortype", "UnrecognizedClientException"),
        ])
        .await;
        let api_key = Secret::new("test-key");
        let bedrock = mocked(&mock, BedrockAuth::ApiKey { api_key });
        assert_eq!(bedrock.verify().await, Ok(()));
        let requests = mock.requests();
        assert_eq!(
            requests[1].line,
            "POST /model/eu.anthropic.claude-haiku-5-5/converse-stream"
        );
        assert_eq!(requests[1].header("authorization"), "Bearer test-key");
        assert_eq!(
            bedrock.verify().await,
            Err(ProviderError::InvalidCredentials)
        );
    }

    #[tokio::test]
    async fn listing_joins_models_and_profiles() {
        let models = r#"{"modelSummaries":[
            {"modelId":"a.chat","modelName":"Chat","providerName":"A",
             "responseStreamingSupported":true,"modelLifecycle":{"status":"ACTIVE"}},
            {"modelId":"a.old","responseStreamingSupported":true,
             "modelLifecycle":{"status":"LEGACY"}}]}"#;
        let profiles = r#"{"inferenceProfileSummaries":[
            {"inferenceProfileId":"eu.a.chat","inferenceProfileName":"EU A Chat",
             "status":"ACTIVE"}]}"#;
        let mock = Mock::start(vec![Canned::json(200, models), Canned::json(200, profiles)]).await;
        let listed = mocked(&mock, keys(None)).list_models().await.unwrap();
        let labels: Vec<&str> = listed.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["A Chat", "EU A Chat"]);
        assert_eq!(
            mock.requests()[0].line,
            "GET /foundation-models?byInferenceType=ON_DEMAND&byOutputModality=TEXT"
        );
    }

    #[tokio::test]
    async fn a_tool_is_asked_for_and_answered() {
        let delta = |payload| ("event", "contentBlockDelta", payload);
        let stream = [
            delta(r#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"hm"}}}"#),
            delta(r#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"signature":"s1"}}}"#),
            ("event", "contentBlockStop", r#"{"contentBlockIndex":0}"#),
            (
                "event",
                "contentBlockStart",
                r#"{"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"t1","name":"search_web"}}}"#,
            ),
            delta(r#"{"contentBlockIndex":1,"delta":{"toolUse":{"input":"{\"query\":"}}}"#),
            delta(r#"{"contentBlockIndex":1,"delta":{"toolUse":{"input":"\"PERSON_1\"}"}}}"#),
            ("event", "contentBlockStop", r#"{"contentBlockIndex":1}"#),
            ("event", "messageStop", r#"{"stopReason":"tool_use"}"#),
            ("event", "metadata", r#"{"usage":{"inputTokens":5}}"#),
        ];
        let mock = Mock::start(vec![chat(&stream, 50), chat(&MESSAGES, 50)]).await;
        let bedrock = mocked(&mock, keys(None));
        let model = "anthropic.claude-v1:0";
        let events = events(bedrock.stream_chat(with_a_tool(model)).await).await;
        let turn = asked(&events);
        assert_eq!(turn.calls[0].input, r#"{"query":"PERSON_1"}"#);
        let _ = bedrock.stream_chat(answered(model, turn)).await;
        let sent = mock.requests();
        assert_eq!(
            sent[0].json()["toolConfig"],
            json!({"tools": [{"toolSpec": {"name": "search_web",
                "description": "Search the web", "inputSchema": {"json": schema()}}}]})
        );
        assert_eq!(
            sent[1].json()["messages"],
            json!([
                {"role": "user", "content": [{"text": "Hello PERSON_1"}]},
                {"role": "assistant", "content": [
                    {"reasoningContent": {"reasoningText": {"text": "hm", "signature": "s1"}}},
                    {"toolUse": {"toolUseId": "t1", "name": "search_web",
                        "input": {"query": "PERSON_1"}}}]},
                {"role": "user", "content": [{"toolResult": {"toolUseId": "t1",
                    "status": "success", "content": [{"text": "nothing"}]}}]},
            ])
        );
    }
}
