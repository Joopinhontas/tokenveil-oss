//! Azure OpenAI, through the v1 API of a Microsoft Foundry resource.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use url::{Host, Url};

use crate::http::{AccessToken, Client};
use crate::openai::{chat_body, send_chat};
use crate::{
    secret, ChatRequest, ChatStream, Model, Provider, ProviderError, ProviderKind, Secret,
    UpstreamAuth,
};

const LOGIN: &str = "https://login.microsoftonline.com";
const SCOPE: &str = "https://ai.azure.com/.default";
/// Azure gives each customer a host name under these domains. Nothing else is
/// accepted, so the resource key cannot be sent elsewhere.
const DOMAINS: [&str; 3] = [
    ".openai.azure.com",
    ".services.ai.azure.com",
    ".cognitiveservices.azure.com",
];

/// How to prove who is calling.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum AzureAuth {
    /// An Entra ID application with the role "Cognitive Services OpenAI User"
    /// on the resource. Preferred: the token it yields lasts about an hour.
    Application {
        tenant_id: String,
        client_id: String,
        #[serde(deserialize_with = "secret::read")]
        client_secret: Secret,
    },
    /// A key of the resource.
    Key {
        #[serde(deserialize_with = "secret::read")]
        api_key: Secret,
    },
}

pub(crate) struct Azure {
    client: Client,
    base: String,
    login: String,
    deployment: String,
    auth: AzureAuth,
}

impl Azure {
    pub(crate) fn new(
        client: Client,
        endpoint: &str,
        deployment: &str,
        auth: AzureAuth,
    ) -> Result<Self, ProviderError> {
        let invalid = ProviderError::InvalidAccount(
            "the endpoint must look like https://name.openai.azure.com",
        );
        let Ok(url) = Url::parse(endpoint.trim()) else {
            return Err(invalid);
        };
        let host = match url.host() {
            Some(Host::Domain(host)) if DOMAINS.iter().any(|d| host.ends_with(d)) => host,
            _ => return Err(invalid),
        };
        if url.scheme() != "https" || url.port().is_some() {
            return Err(invalid);
        }
        if let AzureAuth::Application { tenant_id, .. } = &auth {
            let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
            if tenant_id.is_empty() || !tenant_id.chars().all(plain) {
                return Err(ProviderError::InvalidAccount("the tenant id is not valid"));
            }
        }
        Ok(Self {
            client,
            base: format!("https://{host}/openai/v1"),
            login: LOGIN.to_owned(),
            deployment: deployment.trim().to_owned(),
            auth,
        })
    }

    fn identity(&self) -> Vec<&str> {
        match &self.auth {
            AzureAuth::Key { .. } => vec![],
            AzureAuth::Application {
                tenant_id,
                client_id,
                client_secret,
            } => vec!["entra", tenant_id, client_id, client_secret.expose()],
        }
    }

    async fn sign_in(
        &self,
        tenant: &str,
        client_id: &str,
        client_secret: &Secret,
    ) -> Result<AccessToken, ProviderError> {
        #[derive(Deserialize)]
        struct Token {
            #[serde(deserialize_with = "secret::read")]
            access_token: Secret,
            expires_in: u64,
        }
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "client_credentials")
            .append_pair("client_id", client_id.trim())
            .append_pair("client_secret", client_secret.expose())
            .append_pair("scope", SCOPE)
            .finish();
        let url = format!("{}/{tenant}/oauth2/v2.0/token", self.login);
        let request = self
            .client
            .cloud()
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form);
        let token: Token = match self.client.json(request, &[client_secret.expose()]).await {
            // Entra answers 400 for an unknown application or tenant.
            Err(ProviderError::Rejected { .. }) => return Err(ProviderError::InvalidCredentials),
            reply => reply?,
        };
        Ok(AccessToken {
            value: token.access_token,
            expires: Instant::now() + Duration::from_secs(token.expires_in),
        })
    }

    async fn send(&self, mut body: Value) -> Result<ChatStream, ProviderError> {
        body["model"] = json!(self.deployment);
        let auth = self.upstream_auth().await?;
        let url = format!("{}/chat/completions", self.base);
        let request = self.client.cloud().post(url).json(&body);
        let reply = send_chat(&self.client, request, &auth).await;
        if matches!(reply, Err(ProviderError::InvalidCredentials)) {
            self.client.forget_token(&self.identity());
        }
        reply
    }
}

#[async_trait]
impl Provider for Azure {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Azure
    }

    fn base_url(&self) -> Option<&str> {
        Some(&self.base)
    }

    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError> {
        Ok(match &self.auth {
            AzureAuth::Key { api_key } => UpstreamAuth::Header {
                name: "api-key".to_owned(),
                value: api_key.clone(),
            },
            AzureAuth::Application {
                tenant_id,
                client_id,
                client_secret,
            } => {
                let renew = || self.sign_in(tenant_id, client_id, client_secret);
                UpstreamAuth::Bearer(self.client.token(&self.identity(), renew).await?)
            }
        })
    }

    /// A very short chat, the only call that proves the deployment exists.
    async fn verify(&self) -> Result<(), ProviderError> {
        self.client.forget_token(&self.identity());
        let mut body = chat_body(&ChatRequest::ping(&self.deployment));
        body["max_completion_tokens"] = json!(16);
        self.send(body).await.map(drop)
    }

    /// The models are the customer's own deployments. Listing them needs
    /// management rights that a chat credential should not have.
    async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
        Ok(vec![Model::new(self.deployment.clone(), None)])
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError> {
        if request.model != self.deployment {
            return Err(ProviderError::ModelNotFound);
        }
        let mut body = chat_body(&request);
        body["stream_options"] = json!({"include_usage": true});
        self.send(body).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{client, collect, conversation, Canned, Mock};

    fn application() -> AzureAuth {
        AzureAuth::Application {
            tenant_id: "demo.example".into(),
            client_id: "app 1".into(),
            client_secret: Secret::new("long&lived"),
        }
    }

    fn azure(endpoint: &str, auth: AzureAuth) -> Result<Azure, ProviderError> {
        Azure::new(client(), endpoint, "team-gpt", auth)
    }

    fn mocked(mock: &Mock, auth: AzureAuth) -> Azure {
        let mut azure = azure("https://demo.openai.azure.com/", auth).unwrap();
        azure.base = format!("{}/openai/v1", mock.url);
        azure.login.clone_from(&mock.url);
        azure
    }

    #[test]
    fn only_azure_hosts_are_accepted() {
        let good = azure("https://demo.openai.azure.com/openai/v1", application());
        assert_eq!(
            good.unwrap().base,
            "https://demo.openai.azure.com/openai/v1"
        );
        for endpoint in [
            "http://demo.openai.azure.com",
            "https://demo.openai.azure.com.evil.example",
            "https://evil.example/demo.openai.azure.com",
            "https://demo.openai.azure.com:8443",
            "https://127.0.0.1",
            "demo.openai.azure.com",
        ] {
            assert!(azure(endpoint, application()).is_err(), "{endpoint}");
        }
    }

    #[tokio::test]
    async fn an_application_signs_in_once() {
        let chat = Canned::sse("data: [DONE]\n\n");
        let token = r#"{"token_type":"Bearer","expires_in":3599,"access_token":"short-lived"}"#;
        let mock = Mock::start(vec![Canned::json(200, token), chat.clone(), chat]).await;
        let azure = mocked(&mock, application());
        for _ in 0..2 {
            let reply = azure.stream_chat(conversation("team-gpt")).await;
            assert!(collect(reply).await.1.is_ok());
        }
        let requests = mock.requests();
        assert_eq!(requests[0].line, "POST /demo.example/oauth2/v2.0/token");
        assert_eq!(
            requests[0].body,
            "grant_type=client_credentials&client_id=app+1&client_secret=long%26lived\
             &scope=https%3A%2F%2Fai.azure.com%2F.default"
        );
        assert_eq!(requests[2].line, "POST /openai/v1/chat/completions");
        assert_eq!(requests[2].header("authorization"), "Bearer short-lived");
        assert_eq!(requests[2].json()["model"], "team-gpt");
    }

    #[tokio::test]
    async fn a_key_is_checked_with_a_short_chat() {
        let mock = Mock::start(vec![
            Canned::sse("data: [DONE]\n\n"),
            Canned::json(404, r#"{"error":{"code":"DeploymentNotFound"}}"#),
        ])
        .await;
        let api_key = Secret::new("test-key");
        let azure = mocked(&mock, AzureAuth::Key { api_key });
        assert_eq!(azure.verify().await, Ok(()));
        assert_eq!(azure.verify().await, Err(ProviderError::ModelNotFound));
        assert_eq!(mock.requests()[0].header("api-key"), "test-key");
        let other = azure.stream_chat(conversation("another")).await;
        assert_eq!(other.err(), Some(ProviderError::ModelNotFound));
    }
}
