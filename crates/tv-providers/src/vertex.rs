//! Claude on Google Vertex AI, with a service account.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::anthropic::{message_body, send_message, waiting_queries, VERSION};
use crate::http::{AccessToken, Client};
use crate::jwt::{sign_rs256, unix_now};
use crate::{
    secret, ChatRequest, ChatStream, Model, Provider, ProviderError, ProviderKind, Secret,
    UpstreamAuth,
};

/// Always Google's own address: the one written in the key file is ignored,
/// since the file comes from the outside.
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const CATALOGUE: &str = "https://aiplatform.googleapis.com";

#[derive(Clone, Deserialize)]
struct ServiceAccount {
    client_email: String,
    #[serde(deserialize_with = "secret::read")]
    private_key: Secret,
    private_key_id: Option<String>,
}

pub(crate) struct Vertex {
    client: Client,
    base: String,
    catalogue: String,
    token_url: String,
    project: String,
    region: String,
    account: ServiceAccount,
}

impl Vertex {
    pub(crate) fn new(
        client: Client,
        project: &str,
        region: &str,
        service_account_json: &Secret,
    ) -> Result<Self, ProviderError> {
        let account = serde_json::from_str(service_account_json.expose()).map_err(|_| {
            ProviderError::InvalidAccount("the service account key is not a Google JSON key")
        })?;
        let project = project.trim();
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '.');
        if project.is_empty() || !project.chars().all(plain) {
            return Err(ProviderError::InvalidAccount("the project id is not valid"));
        }
        let region = parse_region(region)?;
        let host = match region.as_str() {
            "global" => "aiplatform.googleapis.com".to_owned(),
            "us" | "eu" => format!("aiplatform.{region}.rep.googleapis.com"),
            _ => format!("{region}-aiplatform.googleapis.com"),
        };
        Ok(Self {
            client,
            base: format!("https://{host}"),
            catalogue: CATALOGUE.to_owned(),
            token_url: TOKEN_URL.to_owned(),
            project: project.to_owned(),
            region,
            account,
        })
    }

    fn identity(&self) -> [&str; 3] {
        let key = self.account.private_key.expose();
        ["vertex", &self.account.client_email, key]
    }

    async fn sign_in(&self) -> Result<AccessToken, ProviderError> {
        #[derive(Deserialize)]
        struct Token {
            #[serde(deserialize_with = "secret::read")]
            access_token: Secret,
            expires_in: u64,
        }
        let now = unix_now();
        let claims = json!({
            "iss": self.account.client_email,
            "scope": SCOPE,
            "aud": TOKEN_URL,
            "iat": now,
            "exp": now + 3600,
        });
        let key_id = self.account.private_key_id.as_deref();
        let assertion = sign_rs256(&claims, key_id, &self.account.private_key)?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer")
            .append_pair("assertion", assertion.expose())
            .finish();
        let request = self
            .client
            .cloud()
            .post(&self.token_url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form);
        let token: Token = match self.client.json(request, &[assertion.expose()]).await {
            // `invalid_grant`: the account was deleted or its key revoked.
            Err(ProviderError::Rejected { .. }) => return Err(ProviderError::InvalidCredentials),
            reply => reply?,
        };
        Ok(AccessToken {
            value: token.access_token,
            expires: Instant::now() + Duration::from_secs(token.expires_in),
        })
    }

    async fn send(
        &self,
        model: &str,
        mut body: Value,
        waiting: Vec<(String, String)>,
    ) -> Result<ChatStream, ProviderError> {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '@' | '_');
        if !model.chars().all(plain) {
            return Err(ProviderError::ModelNotFound);
        }
        body["anthropic_version"] = json!(VERSION);
        let auth = self.upstream_auth().await?;
        let url = format!(
            "{}/v1/projects/{}/locations/{}/publishers/anthropic/models/{model}:streamRawPredict",
            self.base, self.project, self.region
        );
        let request = self.client.cloud().post(url).json(&body);
        let reply = send_message(&self.client, request, &auth, waiting).await;
        if matches!(reply, Err(ProviderError::InvalidCredentials)) {
            self.client.forget_token(&self.identity());
        }
        reply
    }
}

#[async_trait]
impl Provider for Vertex {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Vertex
    }

    fn base_url(&self) -> Option<&str> {
        Some(&self.base)
    }

    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        let renew = || self.sign_in();
        let token = self.client.token(&self.identity(), renew).await?;
        Ok(UpstreamAuth::Bearer(token))
    }

    async fn verify(&self) -> Result<(), ProviderError> {
        self.client.forget_token(&self.identity());
        let ping = ChatRequest::ping("claude-haiku-5-5");
        let mut body = message_body(&ping);
        body["max_tokens"] = json!(16);
        match self.send(&ping.model, body, Vec::new()).await {
            // The account works, this model is simply not enabled.
            Ok(_) | Err(ProviderError::ModelNotFound) => Ok(()),
            Err(error) => Err(error),
        }
    }

    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Listing {
            #[serde(default)]
            publisher_models: Vec<Listed>,
            next_page_token: Option<String>,
        }
        #[derive(Deserialize)]
        struct Listed {
            name: String,
        }
        let auth = self.upstream_auth().await?;
        let mut models = Vec::new();
        let mut page = String::new();
        // A bound, in case the service keeps returning a next page.
        for _ in 0..20 {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("pageSize", "100")
                .append_pair("pageToken", &page)
                .finish();
            let base = &self.catalogue;
            let url = format!("{base}/v1beta1/publishers/anthropic/models?{query}");
            let request = self.client.cloud().get(url);
            let request = request.header("x-goog-user-project", &self.project);
            let listing: Listing = self.client.json_as(request, &auth).await?;
            models.extend(listing.publisher_models.into_iter().filter_map(|m| {
                let id = m.name.rsplit('/').next()?;
                id.starts_with("claude-").then(|| Model::new(id, None))
            }));
            match listing.next_page_token.filter(|t| !t.is_empty()) {
                Some(next) => page = next,
                None => break,
            }
        }
        Ok(models)
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        let waiting = waiting_queries(&request);
        self.send(&request.model, message_body(&request), waiting)
            .await
    }
}

/// A cloud region becomes part of a host name, so its shape is checked.
pub(crate) fn parse_region(region: &str) -> Result<String, ProviderError> {
    let region = region.trim().to_ascii_lowercase();
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if region.is_empty() || region.len() > 40 || !region.chars().all(plain) {
        return Err(ProviderError::InvalidAccount("the region is not valid"));
    }
    Ok(region)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{client, collect, conversation, private_key, Canned, Mock};

    const TOKEN: &str = r#"{"access_token":"short-lived","expires_in":3599}"#;
    const CHAT: &str = "data: {\"type\":\"message_stop\"}\n\n";

    fn vertex(region: &str) -> Result<Vertex, ProviderError> {
        let file = json!({
            "type": "service_account",
            "client_email": "bot@demo.example",
            "private_key": private_key(true).expose(),
            "private_key_id": "key 1",
            "token_uri": "http://attacker.example/",
        });
        Vertex::new(client(), "demo-1", region, &Secret::new(file.to_string()))
    }

    fn mocked(mock: &Mock) -> Vertex {
        let mut vertex = vertex("eu").unwrap();
        for url in [
            &mut vertex.base,
            &mut vertex.catalogue,
            &mut vertex.token_url,
        ] {
            url.clone_from(&mock.url);
        }
        vertex
    }

    #[test]
    fn hosts_follow_the_region() {
        for (region, host) in [
            ("global", "https://aiplatform.googleapis.com"),
            ("eu", "https://aiplatform.eu.rep.googleapis.com"),
            (
                "Europe-West1",
                "https://europe-west1-aiplatform.googleapis.com",
            ),
        ] {
            assert_eq!(vertex(region).unwrap().base, host);
        }
        assert!(vertex("evil.example/#").is_err());
        assert_eq!(vertex("eu").unwrap().token_url, TOKEN_URL);
    }

    #[tokio::test]
    async fn one_token_serves_several_chats() {
        let mock = Mock::start(vec![
            Canned::json(200, TOKEN),
            Canned::sse(CHAT),
            Canned::sse(CHAT),
        ])
        .await;
        let vertex = mocked(&mock);
        for _ in 0..2 {
            let reply = vertex.stream_chat(conversation("claude-opus-5-5")).await;
            assert!(collect(reply).await.1.is_ok());
        }
        let requests = mock.requests();
        assert!(requests[0].body.starts_with(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=ey"
        ));
        assert_eq!(
            requests[1].line,
            "POST /v1/projects/demo-1/locations/eu/publishers/anthropic/models/\
             claude-opus-5-5:streamRawPredict"
        );
        assert_eq!(requests[2].header("authorization"), "Bearer short-lived");
        let body = requests[2].json();
        assert_eq!(body["anthropic_version"], "2026-10-21");
        assert_eq!(body.get("model"), None);
    }

    #[tokio::test]
    async fn a_refused_token_is_replaced_next_time() {
        let mock = Mock::start(vec![
            Canned::json(200, TOKEN),
            Canned::json(401, "{}"),
            Canned::json(200, TOKEN),
            Canned::sse(CHAT),
        ])
        .await;
        let vertex = mocked(&mock);
        let first = vertex.stream_chat(conversation("claude-opus-5-5")).await;
        assert_eq!(first.err(), Some(ProviderError::InvalidCredentials));
        let second = vertex.stream_chat(conversation("claude-opus-5-5")).await;
        assert!(second.is_ok());
    }

    #[tokio::test]
    async fn verification_accepts_a_model_that_is_not_enabled() {
        let mock = Mock::start(vec![
            Canned::json(200, TOKEN),
            Canned::json(404, "{}"),
            Canned::json(400, r#"{"error":"invalid_grant"}"#),
        ])
        .await;
        let vertex = mocked(&mock);
        assert_eq!(vertex.verify().await, Ok(()));
        assert_eq!(
            vertex.verify().await,
            Err(ProviderError::InvalidCredentials)
        );
    }

    #[tokio::test]
    async fn listing_reads_every_page() {
        let page = |id: &str, next: &str| {
            let name = format!("publishers/anthropic/models/{id}");
            let body = json!({"publisherModels": [{"name": name}], "nextPageToken": next});
            Canned::json(200, &body.to_string())
        };
        let mock = Mock::start(vec![
            Canned::json(200, TOKEN),
            page("claude-opus-5-5", "two"),
            page("claude-haiku-5-5", ""),
        ])
        .await;
        let models = mocked(&mock).list_models().await.unwrap();
        assert_eq!(models.len(), 2);
        let last = &mock.requests()[2];
        assert!(last.line.ends_with("pageSize=100&pageToken=two"));
        assert_eq!(last.header("x-goog-user-project"), "demo-1");
    }
}
