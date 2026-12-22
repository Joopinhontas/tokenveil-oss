//! Providers the gateway can talk to, and what it lets through for each.

use axum::http::Method;
use reqwest::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    /// OpenAI API, with an API key.
    OpenAi,
    /// Codex signed in with a ChatGPT account, served by another host.
    ChatGpt,
}

impl Provider {
    /// Splits a path such as `/anthropic/v1/messages`.
    pub fn from_path(path: &str) -> Option<(Self, &str)> {
        [Self::Anthropic, Self::OpenAi, Self::ChatGpt]
            .into_iter()
            .find_map(|provider| {
                let rest = path.strip_prefix('/')?.strip_prefix(provider.name())?;
                (rest.is_empty() || rest.starts_with('/')).then_some((provider, rest))
            })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::ChatGpt => "chatgpt",
        }
    }

    /// Name under which accounts are managed.
    pub fn family(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi | Self::ChatGpt => "openai",
        }
    }

    fn default_base(self) -> &'static str {
        match self {
            Self::Anthropic => "https://api.anthropic.com",
            Self::OpenAi => "https://api.openai.com",
            Self::ChatGpt => "https://chatgpt.com/backend-api/codex",
        }
    }

    /// Whether the body of this request is known well enough to be analysed.
    pub fn serves(self, method: &Method, path: &str) -> bool {
        let posts: &[&str] = match self {
            Self::Anthropic => &["/v1/messages", "/v1/messages/count_tokens"],
            Self::OpenAi => &[
                "/v1/responses",
                "/v1/responses/compact",
                "/v1/chat/completions",
            ],
            Self::ChatGpt => &["/responses", "/responses/compact"],
        };
        let models = match self {
            Self::ChatGpt => "/models",
            _ => "/v1/models",
        };
        if method == Method::POST {
            return posts.contains(&path);
        }
        method == Method::GET
            && path.strip_prefix(models).is_some_and(|rest| {
                rest.is_empty() || rest.strip_prefix('/').is_some_and(is_model_segment)
            })
    }
}

/// A model name that is one path segment. With a slash or two dots, it would
/// lead to any other address of the provider, with the credential of the
/// company.
fn is_model_segment(name: &str) -> bool {
    crate::shape::is_model(name) && !name.contains('/') && !name.contains("..")
}

/// Address of each provider. The host never depends on the request.
#[derive(Debug, Clone)]
pub struct Upstreams {
    anthropic: Url,
    openai: Url,
    chatgpt: Url,
}

#[derive(Debug, thiserror::Error)]
pub enum UpstreamError {
    #[error("invalid upstream address")]
    Invalid,
    #[error("upstream not allowed: use the official address of the provider over HTTPS")]
    NotAllowed,
    #[error("the company connection must use HTTPS")]
    Insecure,
    #[error(
        "the company connection uses a service that does not speak the format of this client \
         (Vertex, or Bedrock outside its Anthropic-compatible endpoint)"
    )]
    OtherFormat,
    /// GitHub documents no HTTP interface for a company use of Copilot. The
    /// one of the editors is private.
    #[error(
        "GitHub does not allow coding agents on a Copilot contract. It works in the TokenVeil chat"
    )]
    NoInterface,
}

impl Default for Upstreams {
    #[allow(clippy::expect_used)] // Constant addresses covered by tests.
    fn default() -> Self {
        let url =
            |provider: Provider| Url::parse(provider.default_base()).expect("constant address");
        Self {
            anthropic: url(Provider::Anthropic),
            openai: url(Provider::OpenAi),
            chatgpt: url(Provider::ChatGpt),
        }
    }
}

impl Upstreams {
    /// Changes the address of a provider, for a regional endpoint or a mock on
    /// this machine. Anything else is refused: credentials are sent there.
    pub fn with(mut self, provider: Provider, base: &str) -> Result<Self, UpstreamError> {
        let url = Url::parse(base).map_err(|_| UpstreamError::Invalid)?;
        let host = url.host_str().unwrap_or_default();
        let official = match provider {
            Provider::Anthropic => host == "api.anthropic.com",
            Provider::OpenAi => host == "api.openai.com" || host.ends_with(".api.openai.com"),
            Provider::ChatGpt => host == "chatgpt.com",
        };
        if !(is_local(&url) || official && url.scheme() == "https" && url.port().is_none()) {
            return Err(UpstreamError::NotAllowed);
        }
        match provider {
            Provider::Anthropic => self.anthropic = url,
            Provider::OpenAi => self.openai = url,
            Provider::ChatGpt => self.chatgpt = url,
        }
        Ok(self)
    }

    pub(crate) fn url(&self, provider: Provider, path: &str, query: Option<&str>) -> Url {
        let base = match provider {
            Provider::Anthropic => &self.anthropic,
            Provider::OpenAi => &self.openai,
            Provider::ChatGpt => &self.chatgpt,
        };
        join(base, path, query)
    }
}

/// Address of a request on a company connection that has its own endpoint.
/// `base` is what the SDK of the provider expects: with `/v1` for OpenAI,
/// without it for Anthropic.
pub fn company_url(
    provider: Provider,
    base: &str,
    path: &str,
    query: Option<&str>,
) -> Result<Url, UpstreamError> {
    let base = Url::parse(base).map_err(|_| UpstreamError::Invalid)?;
    if base.scheme() != "https" && !is_local(&base) {
        return Err(UpstreamError::Insecure);
    }
    let host = base.host_str().unwrap_or_default();
    if host.starts_with("bedrock-runtime") || host.ends_with("aiplatform.googleapis.com") {
        return Err(UpstreamError::OtherFormat);
    }
    if host == "githubcopilot.com" || host.ends_with(".githubcopilot.com") {
        return Err(UpstreamError::NoInterface);
    }
    let path = match provider {
        Provider::OpenAi => path.strip_prefix("/v1").unwrap_or(path),
        Provider::Anthropic | Provider::ChatGpt => path,
    };
    Ok(join(&base, path, query))
}

fn join(base: &Url, path: &str, query: Option<&str>) -> Url {
    let mut url = base.clone();
    let path = format!("{}{path}", url.path().trim_end_matches('/'));
    url.set_path(&path);
    url.set_query(query);
    url
}

fn is_local(url: &Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_routes_are_served() {
        let served = |method: Method, path: &str| {
            Provider::from_path(path).is_some_and(|(p, rest)| p.serves(&method, rest))
        };
        assert!(served(Method::POST, "/anthropic/v1/messages"));
        assert!(served(Method::POST, "/openai/v1/responses"));
        assert!(served(Method::GET, "/chatgpt/models"));
        assert!(served(Method::GET, "/anthropic/v1/models/claude-opus-5-5"));
        assert!(!served(Method::POST, "/anthropic/v1/files"));
        assert!(!served(Method::POST, "/anthropic/v1/messages/batches"));
        assert!(!served(Method::GET, "/anthropic/v1/messages"));
        assert!(!served(Method::GET, "/openai/v1/models/jean@example.com"));
        assert!(!served(Method::POST, "/openai/v1/responses/"));
        assert!(!served(Method::POST, "/anthropicv1/messages"));
        // A model name must not walk to another address of the provider.
        assert!(!served(
            Method::GET,
            "/anthropic/v1/models/claude/../../v1/files"
        ));
        assert!(!served(Method::GET, "/openai/v1/models/gpt/../../v1/files"));
        assert!(!served(Method::GET, "/openai/v1/models/gpt-5.5/extra"));
        assert!(!served(Method::GET, "/chatgpt/models/gpt..x"));
        assert!(served(
            Method::GET,
            "/openai/v1/models/ft:gpt-5.5:acme::a1B2"
        ));
    }

    #[test]
    fn credentials_only_go_to_official_hosts() {
        let set = |provider, base| Upstreams::default().with(provider, base).is_ok();
        assert!(set(Provider::OpenAi, "https://eu.api.openai.com"));
        assert!(set(Provider::Anthropic, "http://127.0.0.1:8640/mock"));
        assert!(!set(Provider::Anthropic, "http://api.anthropic.com"));
        assert!(!set(Provider::Anthropic, "https://api.openai.com"));
        assert!(!set(
            Provider::OpenAi,
            "https://evil-api.openai.com.example"
        ));
        assert!(!set(
            Provider::Anthropic,
            "https://api.anthropic.com@evil.example"
        ));
        assert!(!set(Provider::Anthropic, "https://api.anthropic.com:8443"));
        let url = Upstreams::default().url(Provider::ChatGpt, "/responses", None);
        assert_eq!(
            url.as_str(),
            "https://chatgpt.com/backend-api/codex/responses"
        );
    }

    #[test]
    fn company_endpoints_follow_the_convention_of_each_sdk() {
        let url = |provider, base, path| company_url(provider, base, path, None);
        assert_eq!(
            url(
                Provider::OpenAi,
                "https://acme.openai.azure.com/openai/v1/",
                "/v1/responses"
            )
            .unwrap()
            .as_str(),
            "https://acme.openai.azure.com/openai/v1/responses"
        );
        assert_eq!(
            url(
                Provider::Anthropic,
                "https://acme.services.ai.azure.com/anthropic",
                "/v1/messages"
            )
            .unwrap()
            .as_str(),
            "https://acme.services.ai.azure.com/anthropic/v1/messages"
        );
        for base in [
            "http://llm.example",
            "https://bedrock-runtime.eu-west-3.amazonaws.com",
            "https://europe-west1-aiplatform.googleapis.com/v1/projects/p",
            "https://api.githubcopilot.com",
            "https://api.business.githubcopilot.com",
        ] {
            assert!(url(Provider::Anthropic, base, "/v1/messages").is_err());
        }
    }
}
