use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{Provider, ProviderError};

const FRESH: Duration = Duration::from_secs(30 * 60);
/// After a failure, the provider is asked again this soon.
const RETRY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Claude,
    Openai,
    Gemini,
    Mistral,
    Azure,
    Bedrock,
    Vertex,
    Copilot,
    /// Any server that speaks the OpenAI chat format: Ollama, vLLM, LM Studio.
    Local,
}

impl ProviderKind {
    pub const ALL: [Self; 9] = [
        Self::Claude,
        Self::Openai,
        Self::Gemini,
        Self::Mistral,
        Self::Azure,
        Self::Bedrock,
        Self::Vertex,
        Self::Copilot,
        Self::Local,
    ];

    /// Whether the models of this provider can ask for a tool. GitHub gives no
    /// way to offer one to Copilot that its own runtime would not run.
    pub fn uses_tools(self) -> bool {
        self != Self::Copilot
    }

    /// Whether the provider can search the web by itself while it answers.
    pub fn searches_the_web(self) -> bool {
        matches!(self, Self::Claude | Self::Vertex | Self::Gemini)
    }

    /// Stable identifier used in the API and in storage.
    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Openai => "openai",
            Self::Gemini => "gemini",
            Self::Mistral => "mistral",
            Self::Azure => "azure",
            Self::Bedrock => "bedrock",
            Self::Vertex => "vertex",
            Self::Copilot => "copilot",
            Self::Local => "local",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude (Anthropic)",
            Self::Openai => "OpenAI",
            Self::Gemini => "Gemini (Google)",
            Self::Mistral => "Mistral",
            Self::Azure => "Azure OpenAI",
            Self::Bedrock => "Amazon Bedrock",
            Self::Vertex => "Google Vertex AI",
            Self::Copilot => "GitHub Copilot",
            Self::Local => "Self-hosted model",
        }
    }

    /// Models to offer when a provider's own list cannot be read. Checked in
    /// each provider's documentation on 2026-12-18. Empty where the models
    /// depend on the customer.
    fn fallback(self) -> &'static [&'static str] {
        match self {
            Self::Claude | Self::Vertex => {
                &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
            }
            Self::Openai => &["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6-luna"],
            Self::Gemini => &["gemini-4-carbon", "gemini-4-neon", "gemini-3.8-flash"],
            Self::Mistral => &[
                "mistral-large-latest",
                "mistral-medium-latest",
                "mistral-small-latest",
            ],
            Self::Bedrock => &[
                "global.anthropic.claude-opus-5-5",
                "global.anthropic.claude-sonnet-5-5",
                "global.anthropic.claude-haiku-5-5",
            ],
            Self::Azure | Self::Copilot | Self::Local => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Model {
    /// The exact name to put in a [`crate::ChatRequest`].
    pub id: String,
    pub label: String,
}

impl Model {
    pub(crate) fn new(id: impl Into<String>, label: Option<String>) -> Self {
        let id = id.into();
        let label = label.unwrap_or_else(|| id.clone());
        Self { id, label }
    }
}

/// Keeps the newest model of each family, in the order of the list: of
/// `claude-opus-4-8` and `claude-opus-5-5`, the second remains. For a short
/// menu; the complete list stays available to administrators.
pub fn newest_per_family(models: &[Model]) -> Vec<Model> {
    let mut kept: Vec<(String, Vec<u32>, &Model)> = Vec::new();
    for model in models {
        let (family, version) = split_version(&model.id);
        match kept.iter_mut().find(|(known, ..)| *known == family) {
            Some(best) if version > best.1 => *best = (family, version, model),
            Some(_) => {}
            None => kept.push((family, version, model)),
        }
    }
    kept.into_iter().map(|(.., model)| model.clone()).collect()
}

/// Separates a model name into its family and its version. A release date is
/// not a version: `claude-opus-4-20250514` is older than `claude-opus-4-1`.
fn split_version(id: &str) -> (String, Vec<u32>) {
    let mut family = Vec::new();
    let mut version = Vec::new();
    // Bedrock ends names with a revision, as in `...-v1:0`.
    let id = id.split(':').next().unwrap_or(id);
    for part in id.split(['-', '@']) {
        let numbers: Option<Vec<u32>> = part.split('.').map(|n| n.parse().ok()).collect();
        match numbers {
            Some(_) if part.len() == 8 => {}
            Some(numbers) => version.extend(numbers),
            None if part == "v1" || part == "v2" => {}
            None => family.push(part),
        }
    }
    (family.join("-"), version)
}

/// What to show in a model menu.
#[derive(Debug, Clone)]
pub struct ModelList {
    pub models: Vec<Model>,
    /// Set when the provider could not be asked: the list is then the last
    /// known one, or a dated list kept in this crate.
    pub problem: Option<ProviderError>,
}

struct Entry {
    list: ModelList,
    refresh_at: Instant,
}

/// Remembers the model list of each account for half an hour.
#[derive(Default)]
pub struct ModelCache(Mutex<HashMap<String, Entry>>);

impl ModelCache {
    /// `account` identifies the stored connection, for example its id.
    pub async fn get(&self, account: &str, provider: &dyn Provider) -> ModelList {
        if let Some(entry) = self.entries().get(account) {
            if entry.refresh_at > Instant::now() {
                return entry.list.clone();
            }
        }
        let listed = provider.list_models().await;
        let mut entries = self.entries();
        let (list, life) = match listed {
            Ok(models) => {
                let problem = None;
                (ModelList { models, problem }, FRESH)
            }
            Err(problem) => {
                let known = entries.remove(account).map(|e| e.list.models);
                let models = known.unwrap_or_else(|| {
                    let names = provider.kind().fallback().iter();
                    names.map(|id| Model::new(*id, None)).collect()
                });
                let problem = Some(problem);
                (ModelList { models, problem }, RETRY)
            }
        };
        let entry = Entry {
            list: list.clone(),
            refresh_at: Instant::now() + life,
        };
        entries.insert(account.to_owned(), entry);
        list
    }

    /// To call when the credentials of an account change or disappear.
    pub fn forget(&self, account: &str) {
        self.entries().remove(account);
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChatRequest, ChatStream};

    fn newest(ids: &[&str]) -> Vec<String> {
        let models: Vec<Model> = ids.iter().map(|id| Model::new(*id, None)).collect();
        let newest = newest_per_family(&models);
        newest.into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn the_newest_of_each_family_is_kept() {
        assert_eq!(
            newest(&[
                "claude-opus-4-20250514",
                "claude-opus-4-1-20250805",
                "claude-sonnet-5",
                "claude-sonnet-5-5",
                "gpt-6-sol",
                "gpt-6.2-sol",
                "gpt-6-luna",
                "gemini-3.5-flash-lite",
                "gemini-3.8-flash",
                "mistral-large-2411",
                "mistral-large-2512",
            ]),
            [
                "claude-opus-4-1-20250805",
                "claude-sonnet-5-5",
                "gpt-6.2-sol",
                "gpt-6-luna",
                "gemini-3.5-flash-lite",
                "gemini-3.8-flash",
                "mistral-large-2512",
            ]
        );
        assert_eq!(
            newest(&[
                "eu.anthropic.claude-haiku-4-5-20251001-v1:0",
                "eu.anthropic.claude-haiku-5-5",
                "global.anthropic.claude-haiku-5-5",
            ]),
            [
                "eu.anthropic.claude-haiku-5-5",
                "global.anthropic.claude-haiku-5-5"
            ]
        );
    }

    struct Scripted(Mutex<Vec<Result<Vec<Model>, ProviderError>>>);

    #[async_trait::async_trait]
    impl Provider for Scripted {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Claude
        }
        fn base_url(&self) -> Option<&str> {
            None
        }
        async fn upstream_auth(&self) -> Result<crate::UpstreamAuth, ProviderError> {
            unreachable!()
        }
        async fn verify(&self) -> Result<(), ProviderError> {
            Ok(())
        }
        async fn list_models(&self) -> Result<Vec<Model>, ProviderError> {
            self.0.lock().unwrap().remove(0)
        }
        async fn stream_chat(&self, _: ChatRequest) -> Result<ChatStream, ProviderError> {
            Err(ProviderError::Unavailable)
        }
    }

    #[tokio::test]
    async fn a_failed_listing_is_reported_and_never_empties_the_menu() {
        let cache = ModelCache::default();
        let provider = Scripted(Mutex::new(vec![
            Err(ProviderError::Unavailable),
            Ok(vec![Model::new("live", None)]),
            Err(ProviderError::Timeout),
        ]));
        let expire = || {
            cache.entries().get_mut("a").unwrap().refresh_at = Instant::now();
        };

        let first = cache.get("a", &provider).await;
        assert_eq!(first.problem, Some(ProviderError::Unavailable));
        assert_eq!(first.models[0].id, "claude-opus-5-5");

        expire();
        assert_eq!(cache.get("a", &provider).await.models[0].id, "live");
        assert_eq!(cache.get("a", &provider).await.problem, None);

        expire();
        let last = cache.get("a", &provider).await;
        assert_eq!(last.problem, Some(ProviderError::Timeout));
        assert_eq!(last.models[0].id, "live");
    }
}
