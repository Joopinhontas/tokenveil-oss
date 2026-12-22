//! Gateway for one developer, with a demonstration engine that only knows a
//! few patterns. For tests against mock providers, never for real data.
//!
//! ```text
//! cargo run -p tv-gateway --example local -- \
//!     [--listen 127.0.0.1:8610] [--anthropic URL] [--openai URL] [--chatgpt URL] \
//!     [--term "Some Name"]... [--allow-media]
//! ```

use std::error::Error;
use std::sync::Arc;

use regex::Regex;
use tv_core::{
    Activity, ActivityLog, DetectOptions, Engine, EngineError, EntityType, MemoryStore, Span,
    StoreError,
};
use tv_gateway::{router, GatewayConfig, GatewayState, Provider};

struct DemoEngine {
    rules: Vec<(EntityType, Regex)>,
    version: String,
}

impl DemoEngine {
    fn new(terms: &[String]) -> Result<Self, Box<dyn Error>> {
        let mut rules =
            vec![
            ("EMAIL", r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+".to_owned()),
            ("IP_ADDRESS", r"\b(?:\d{1,3}\.){3}\d{1,3}\b".to_owned()),
            ("IBAN", r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?\b".to_owned()),
            ("PHONE", r"(?:\+33|\b0)[ .]?[1-9](?:[ .]?\d{2}){4}\b".to_owned()),
            ("API_SECRET", r"\b(?:sk|ghp|glpat|xoxb)[-_][A-Za-z0-9_-]{16,}".to_owned()),
            ("API_SECRET", r"\bAKIA[A-Z0-9]{16}\b".to_owned()),
            (
                "PASSWORD",
                r#"(?i)(?:password|passwd|secret|api_key|token)["']?\s*[:=]\s*["']?[^\s"',;<]{6,}"#
                    .to_owned(),
            ),
        ];
        rules.extend(terms.iter().map(|term| ("CUSTOM", regex::escape(term))));
        let version = format!("demo-{}", terms.join("|"));
        let rules = rules
            .into_iter()
            .map(|(entity, pattern)| Ok((EntityType::new(entity)?, Regex::new(&pattern)?)))
            .collect::<Result<_, Box<dyn Error>>>()?;
        Ok(Self { rules, version })
    }
}

impl Engine for DemoEngine {
    fn version(&self) -> &str {
        &self.version
    }

    fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        let spans = self.rules.iter().flat_map(|(entity, rule)| {
            rule.find_iter(text).map(|found| {
                // For `password = value`, only the value is sensitive.
                let name = match entity.as_str() {
                    "PASSWORD" => found.as_str().find([':', '=']).map_or(0, |at| {
                        let value = &found.as_str()[at + 1..];
                        at + 1 + value.len() - value.trim_start_matches([' ', '"', '\'']).len()
                    }),
                    _ => 0,
                };
                Span {
                    start: found.start() + name,
                    end: found.end(),
                    entity: entity.clone(),
                    score: 0.9,
                }
            })
        });
        Ok(spans.collect())
    }
}

/// Prints what happened to each request.
struct Console;

impl ActivityLog for Console {
    fn record(&self, activity: Activity) -> Result<(), StoreError> {
        println!("{activity:?}");
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut listen = "127.0.0.1:8610".to_owned();
    let mut config = GatewayConfig::default();
    let mut terms = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--allow-media" {
            config.allow_media = true;
            continue;
        }
        let value = args.next().ok_or(format!("{arg} needs a value"))?;
        let provider = match arg.as_str() {
            "--listen" => {
                listen = value;
                continue;
            }
            "--term" => {
                terms.push(value);
                continue;
            }
            "--anthropic" => Provider::Anthropic,
            "--openai" => Provider::OpenAi,
            "--chatgpt" => Provider::ChatGpt,
            _ => return Err(format!("unknown option {arg}").into()),
        };
        config.upstreams = config.upstreams.with(provider, &value)?;
    }

    let state = GatewayState::new(
        Arc::new(DemoEngine::new(&terms)?),
        Arc::new(MemoryStore::default()),
        Arc::new(Console),
        config,
    )?;
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    println!("listening on http://{}", listener.local_addr()?);
    println!("ANTHROPIC_BASE_URL=http://{listen}/anthropic");
    println!("Codex base_url = \"http://{listen}/openai/v1\"");
    axum::serve(listener, router(state)).await?;
    Ok(())
}
