use serde::Deserialize;
use serde_json::json;

use crate::anthropic::Anthropic;
use crate::azure::{Azure, AzureAuth};
use crate::bedrock::{Bedrock, BedrockAuth};
use crate::copilot::{App, Copilot};
use crate::gemini::Gemini;
use crate::openai::OpenAi;
use crate::vertex::Vertex;
use crate::{secret, Client, Provider, ProviderError, ProviderKind, Secret};

/// Who owns an account, and so who chose the addresses inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Entered by an administrator for the whole company.
    Company,
    /// Entered by one person, for that person.
    Person,
}

/// Everything needed to call one provider, as sent by the connection forms.
///
/// ```
/// # use tv_providers::{Account, ProviderKind};
/// let account = Account::from_json(r#"{"provider": "mistral", "api_key": "a key"}"#)?;
/// assert_eq!(account.kind(), ProviderKind::Mistral);
/// # Ok::<(), tv_providers::ProviderError>(())
/// ```
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase")]
pub enum Account {
    Claude {
        #[serde(deserialize_with = "secret::read")]
        api_key: Secret,
    },
    Openai {
        #[serde(deserialize_with = "secret::read")]
        api_key: Secret,
    },
    Gemini {
        #[serde(deserialize_with = "secret::read")]
        api_key: Secret,
    },
    Mistral {
        #[serde(deserialize_with = "secret::read")]
        api_key: Secret,
    },
    Azure {
        endpoint: String,
        deployment: String,
        #[serde(flatten)]
        auth: AzureAuth,
    },
    Bedrock {
        aws_region: String,
        #[serde(flatten)]
        auth: BedrockAuth,
    },
    Vertex {
        project_id: String,
        region: String,
        /// The whole JSON key file of a service account.
        #[serde(deserialize_with = "secret::read")]
        service_account_json: Secret,
    },
    /// Company accounts only, see [`Account::connect`].
    Copilot {
        /// `host:port` of the Copilot runtime, on a private network.
        runtime: String,
        /// `COPILOT_CONNECTION_TOKEN` of the runtime.
        #[serde(default, deserialize_with = "secret::read_optional")]
        runtime_token: Option<Secret>,
        /// The app id or the client id of the GitHub App.
        app_id: String,
        installation_id: String,
        #[serde(deserialize_with = "secret::read")]
        private_key: Secret,
    },
    /// Company accounts only, see [`Account::connect`].
    Local {
        base_url: String,
        #[serde(default, deserialize_with = "secret::read_optional")]
        api_key: Option<Secret>,
    },
}

impl Account {
    /// Reads a submitted form, or what [`Account::to_plaintext_json`] wrote.
    /// Unlike serde's, the error never quotes a value.
    pub fn from_json(json: &str) -> Result<Self, ProviderError> {
        serde_json::from_str(json)
            .map_err(|_| ProviderError::InvalidAccount("the account form is incomplete"))
    }

    /// The account in clear, credentials included. Only for encrypted storage.
    pub fn to_plaintext_json(&self) -> Secret {
        let mut value = match self {
            Self::Claude { api_key }
            | Self::Openai { api_key }
            | Self::Gemini { api_key }
            | Self::Mistral { api_key } => json!({"api_key": api_key.expose()}),
            Self::Azure {
                endpoint,
                deployment,
                auth,
            } => {
                let mut value = match auth {
                    AzureAuth::Key { api_key } => json!({"api_key": api_key.expose()}),
                    AzureAuth::Application {
                        tenant_id,
                        client_id,
                        client_secret,
                    } => json!({
                        "tenant_id": tenant_id,
                        "client_id": client_id,
                        "client_secret": client_secret.expose(),
                    }),
                };
                value["endpoint"] = json!(endpoint);
                value["deployment"] = json!(deployment);
                value
            }
            Self::Bedrock { aws_region, auth } => {
                let mut value = match auth {
                    BedrockAuth::ApiKey { api_key } => json!({"api_key": api_key.expose()}),
                    BedrockAuth::Keys {
                        aws_access_key,
                        aws_secret_key,
                        aws_role_arn,
                        aws_external_id,
                    } => json!({
                        "aws_access_key": aws_access_key.expose(),
                        "aws_secret_key": aws_secret_key.expose(),
                        "aws_role_arn": aws_role_arn,
                        "aws_external_id": aws_external_id,
                    }),
                };
                value["aws_region"] = json!(aws_region);
                value
            }
            Self::Vertex {
                project_id,
                region,
                service_account_json,
            } => json!({
                "project_id": project_id,
                "region": region,
                "service_account_json": service_account_json.expose(),
            }),
            Self::Copilot {
                runtime,
                runtime_token,
                app_id,
                installation_id,
                private_key,
            } => json!({
                "runtime": runtime,
                "runtime_token": runtime_token.as_ref().map(Secret::expose),
                "app_id": app_id,
                "installation_id": installation_id,
                "private_key": private_key.expose(),
            }),
            Self::Local { base_url, api_key } => json!({
                "base_url": base_url,
                "api_key": api_key.as_ref().map(Secret::expose),
            }),
        };
        value["provider"] = json!(self.kind().id());
        Secret::new(value.to_string())
    }

    pub fn kind(&self) -> ProviderKind {
        match self {
            Self::Claude { .. } => ProviderKind::Claude,
            Self::Openai { .. } => ProviderKind::Openai,
            Self::Gemini { .. } => ProviderKind::Gemini,
            Self::Mistral { .. } => ProviderKind::Mistral,
            Self::Azure { .. } => ProviderKind::Azure,
            Self::Bedrock { .. } => ProviderKind::Bedrock,
            Self::Vertex { .. } => ProviderKind::Vertex,
            Self::Copilot { .. } => ProviderKind::Copilot,
            Self::Local { .. } => ProviderKind::Local,
        }
    }

    /// Something to recognise the account by on screen: the last characters of
    /// its key, or the public name of its service identity.
    pub fn hint(&self) -> String {
        match self {
            Self::Claude { api_key }
            | Self::Openai { api_key }
            | Self::Gemini { api_key }
            | Self::Mistral { api_key }
            | Self::Azure {
                auth: AzureAuth::Key { api_key },
                ..
            }
            | Self::Bedrock {
                auth: BedrockAuth::ApiKey { api_key },
                ..
            }
            | Self::Bedrock {
                auth:
                    BedrockAuth::Keys {
                        aws_access_key: api_key,
                        ..
                    },
                ..
            } => last_characters(api_key),
            Self::Azure {
                auth: AzureAuth::Application { client_id, .. },
                ..
            } => client_id.clone(),
            Self::Vertex { project_id, .. } => project_id.clone(),
            Self::Copilot { app_id, .. } => app_id.clone(),
            Self::Local { base_url, .. } => base_url.clone(),
        }
    }

    /// Checks the form and prepares the calls. Nothing is sent yet: use
    /// [`Provider::verify`] for a live test.
    ///
    /// Only a company account may name the address of a server. With a personal
    /// one, any employee could make this server call hosts of the internal
    /// network.
    pub fn connect(
        &self,
        client: &Client,
        owner: Owner,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        let client = client.clone();
        Ok(match self {
            Self::Claude { api_key } => Box::new(Anthropic::new(client, filled(api_key)?)),
            Self::Openai { api_key } => Box::new(OpenAi::official(client, filled(api_key)?)),
            Self::Gemini { api_key } => Box::new(Gemini::new(client, filled(api_key)?)),
            Self::Mistral { api_key } => Box::new(OpenAi::mistral(client, filled(api_key)?)),
            Self::Azure {
                endpoint,
                deployment,
                auth,
            } => Box::new(Azure::new(client, endpoint, deployment, auth.clone())?),
            Self::Bedrock { aws_region, auth } => {
                Box::new(Bedrock::new(client, aws_region, auth.clone())?)
            }
            Self::Vertex {
                project_id,
                region,
                service_account_json,
            } => Box::new(Vertex::new(
                client,
                project_id,
                region,
                service_account_json,
            )?),
            Self::Copilot { .. } | Self::Local { .. } if owner == Owner::Person => {
                return Err(ProviderError::InvalidAccount(
                    "only an administrator can connect this kind of account",
                ));
            }
            Self::Copilot {
                runtime,
                runtime_token,
                app_id,
                installation_id,
                private_key,
            } => {
                let app = App {
                    id: app_id.trim().to_owned(),
                    installation: installation_id.trim().to_owned(),
                    private_key: filled(private_key)?,
                };
                Box::new(Copilot::new(client, runtime, runtime_token.clone(), app)?)
            }
            Self::Local { base_url, api_key } => {
                Box::new(OpenAi::compatible(client, base_url, api_key.clone())?)
            }
        })
    }
}

fn filled(key: &Secret) -> Result<Secret, ProviderError> {
    if key.expose().is_empty() {
        return Err(ProviderError::InvalidAccount("the key is empty"));
    }
    Ok(key.clone())
}

fn last_characters(secret: &Secret) -> String {
    let characters: Vec<char> = secret.expose().chars().collect();
    // Four characters of a short key would give too much of it away.
    match characters.len() {
        0..=15 => "...".to_owned(),
        length => format!("...{}", characters[length - 4..].iter().collect::<String>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::private_key;
    use crate::Timeouts;

    fn forms() -> Vec<String> {
        let file =
            json!({"client_email": "a@b.example", "private_key": private_key(true).expose()});
        let key = ["not a real key ", "WXYZ"].concat();
        [
            json!({"provider": "claude", "api_key": key}),
            json!({"provider": "openai", "api_key": key}),
            json!({"provider": "gemini", "api_key": key}),
            json!({"provider": "mistral", "api_key": key}),
            json!({"provider": "azure", "endpoint": "https://a.openai.azure.com",
                   "deployment": "d", "api_key": key}),
            json!({"provider": "azure", "endpoint": "https://a.openai.azure.com",
                   "deployment": "d", "tenant_id": "t", "client_id": "c", "client_secret": key}),
            json!({"provider": "bedrock", "aws_region": "eu-west-3", "api_key": key}),
            json!({"provider": "bedrock", "aws_region": "eu-west-3",
                   "aws_access_key": key, "aws_secret_key": key}),
            json!({"provider": "bedrock", "aws_region": "eu-west-3", "aws_access_key": key,
                   "aws_secret_key": key, "aws_role_arn": "r", "aws_external_id": "e"}),
            json!({"provider": "vertex", "project_id": "p", "region": "eu",
                   "service_account_json": file.to_string()}),
            json!({"provider": "copilot", "runtime": "localhost:4321", "app_id": "1",
                   "installation_id": "2", "private_key": key, "runtime_token": key}),
            json!({"provider": "local", "base_url": "http://localhost:11434/v1"}),
        ]
        .iter()
        .map(ToString::to_string)
        .collect()
    }

    #[test]
    fn accounts_survive_storage_and_stay_hidden() {
        let client = Client::new(Timeouts::default()).unwrap();
        for form in forms() {
            let account = Account::from_json(&form).unwrap();
            let stored = account.to_plaintext_json();
            let again = Account::from_json(stored.expose()).unwrap();
            assert_eq!(again.to_plaintext_json().expose(), stored.expose());

            let provider = account.connect(&client, Owner::Company).unwrap();
            assert_eq!(provider.kind(), account.kind());
            let personal = account.connect(&client, Owner::Person);
            let company_only = [ProviderKind::Copilot, ProviderKind::Local];
            assert_eq!(personal.is_err(), company_only.contains(&account.kind()));

            let shown = format!("{account:?} {}", account.hint());
            assert!(!shown.contains("real key WXYZ"), "{shown}");
        }
    }

    #[tokio::test]
    async fn the_gateway_gets_a_credential_in_its_usual_place() {
        let client = Client::new(Timeouts::default()).unwrap();
        let mut seen = Vec::new();
        for form in forms() {
            let account = Account::from_json(&form).unwrap();
            if form.contains("tenant_id") || form.contains("aws_role_arn") {
                continue; // These need an exchange, tested in their modules.
            }
            if account.kind() == ProviderKind::Vertex {
                continue;
            }
            let provider = account.connect(&client, Owner::Company).unwrap();
            let auth = provider.upstream_auth().await;
            let auth = auth.map(|auth| format!("{auth:?}"));
            seen.push(format!(
                "{} {}",
                account.kind().id(),
                auth.unwrap_or_default()
            ));
        }
        assert_eq!(
            seen,
            [
                "claude Header(x-api-key: [secret])",
                "openai Bearer([secret])",
                "gemini Header(x-goog-api-key: [secret])",
                "mistral Bearer([secret])",
                "azure Header(api-key: [secret])",
                "bedrock Bearer([secret])",
                "bedrock Signed",
                "copilot ",
                "local Bearer([secret])",
            ]
        );
    }

    #[test]
    fn incomplete_forms_are_refused_without_quoting_them() {
        for form in [
            r#"{"provider": "claude"}"#,
            r#"{"provider": "azure", "endpoint": "private", "deployment": "d"}"#,
            r#"{"provider": "unknown", "api_key": "private"}"#,
            "private",
        ] {
            let error = Account::from_json(form).unwrap_err();
            assert!(!error.to_string().contains("private"));
        }
        let empty = Account::from_json(r#"{"provider": "claude", "api_key": " "}"#).unwrap();
        let client = Client::new(Timeouts::default()).unwrap();
        assert!(empty.connect(&client, Owner::Person).is_err());
    }

    #[test]
    fn identifiers_match_the_forms() {
        for kind in ProviderKind::ALL {
            let quoted = format!("\"{}\"", kind.id());
            assert_eq!(serde_json::to_string(&kind).unwrap(), quoted);
        }
    }
}
