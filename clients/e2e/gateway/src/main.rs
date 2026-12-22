//! The real gateway for the end-to-end suite, configured by one JSON argument.
//!
//! By default its engine is told every planted value, so a leak is a fault of the gateway and not
//! of the detection, which has its own tests. With `models`, it is the engine of the product.

use std::error::Error;
use std::sync::Arc;

use serde::Deserialize;
use tv_core::{
    Activity, ActivityLog, CompanyCredential, Credential, CredentialRequest, DetectOptions, Engine,
    EngineError, EntityType, KeyVerifier, MemoryStore, Refusal, Secret, Span, StoreError,
    UpstreamAuth, UpstreamCredentials,
};
use tv_engine::{DefaultEngine, EngineConfig};
use tv_gateway::{router, GatewayConfig, GatewayState, Provider};

#[derive(Deserialize)]
struct Settings {
    listen: String,
    upstream: String,
    planted: Vec<(String, String)>,
    /// Directory of the detection models, to use the real engine.
    models: Option<String>,
    /// Absent for a developer who runs the gateway alone.
    company: Option<Company>,
}

#[derive(Clone, Deserialize)]
struct Company {
    employee_key: String,
    credential: String,
    personal_accounts: bool,
}

struct Planted(Vec<(EntityType, String)>);

impl Engine for Planted {
    fn version(&self) -> &str {
        "planted"
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let spans = self.0.iter().flat_map(|(entity, value)| {
            text.match_indices(value).map(|(start, value)| Span {
                start,
                end: start + value.len(),
                entity: entity.clone(),
                score: 1.0,
            })
        });
        Ok(spans.collect())
    }
}

struct Console;

impl ActivityLog for Console {
    fn record(&self, activity: Activity) -> Result<(), StoreError> {
        println!("{activity:?}");
        Ok(())
    }
}

impl KeyVerifier for Company {
    fn verify(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok((key == self.employee_key).then(|| "employee".to_owned()))
    }
}

impl UpstreamCredentials for Company {
    fn resolve(&self, request: &CredentialRequest<'_>) -> Result<Credential, StoreError> {
        if request.client_sent_own {
            return Ok(if self.personal_accounts {
                Credential::Personal(None)
            } else {
                Credential::Refused(Refusal::PersonalAccountsOff)
            });
        }
        let credential = Secret::new(self.credential.clone());
        let auth = if request.provider == "anthropic" {
            UpstreamAuth::Header {
                name: "x-api-key".to_owned(),
                value: credential,
            }
        } else {
            UpstreamAuth::Bearer(credential)
        };
        Ok(Credential::Company(CompanyCredential {
            connection: "main".to_owned(),
            base_url: None,
            auth,
        }))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let argument = std::env::args().nth(1).ok_or("usage: e2e-gateway JSON")?;
    let settings: Settings = serde_json::from_str(&argument)?;
    let mut config = GatewayConfig::default();
    for provider in [Provider::Anthropic, Provider::OpenAi, Provider::ChatGpt] {
        config.upstreams = config.upstreams.with(provider, &settings.upstream)?;
    }
    let planted = settings
        .planted
        .into_iter()
        .map(|(entity, value)| Ok((EntityType::new(entity)?, value)))
        .collect::<Result<_, Box<dyn Error>>>()?;
    let engine: Arc<dyn Engine> = match settings.models {
        Some(models) => {
            Arc::new(DefaultEngine::load(&EngineConfig::new(models))?)
        }
        None => Arc::new(Planted(planted)),
    };
    let mut state = GatewayState::new(
        engine,
        Arc::new(MemoryStore::default()),
        Arc::new(Console),
        config,
    )?;
    if let Some(company) = settings.company {
        let company = Arc::new(company);
        state = state.with_accounts(company.clone(), company);
    }
    let listener = tokio::net::TcpListener::bind(&settings.listen).await?;
    axum::serve(listener, router(state)).await?;
    Ok(())
}
