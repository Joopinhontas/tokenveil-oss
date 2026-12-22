//! Streaming chat with AI providers.
//!
//! This crate sits after anonymisation and only ever receives text that is
//! already safe to send. [`SafeText`] carries that promise in the types.
//!
//! ```no_run
//! # async fn example(anonymized: tv_core::Anonymized) -> Result<(), tv_providers::ProviderError> {
//! use futures_util::StreamExt;
//! use tv_providers::{Account, ChatEvent, ChatRequest, Client, Owner, Timeouts, Turn};
//!
//! let client = Client::new(Timeouts::default())?;
//! let account = Account::from_json(r#"{"provider": "claude", "api_key": "a key"}"#)?;
//! let provider = account.connect(&client, Owner::Company)?;
//! let request = ChatRequest::new("claude-sonnet-5-5", None, vec![Turn::user(anonymized.into())])?;
//! let mut stream = provider.stream_chat(request).await?;
//! while let Some(event) = stream.next().await {
//!     match event? {
//!         ChatEvent::Text(text) => print!("{text}"),
//!         ChatEvent::Searched { .. } | ChatEvent::Asked(_) => {}
//!         ChatEvent::Done { reason, usage } => println!("{reason:?}, {usage:?}"),
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Dropping the stream closes the connection, which is how a chat is cancelled.

mod account;
mod anthropic;
mod azure;
mod bedrock;
mod copilot;
mod error;
mod gemini;
mod http;
mod jwt;
mod message;
mod models;
mod openai;
mod secret;
mod sse;
mod stream;
#[cfg(test)]
mod testing;
mod vertex;

use async_trait::async_trait;

pub use account::{Account, Owner};
pub use azure::AzureAuth;
pub use bedrock::BedrockAuth;
pub use error::ProviderError;
pub use http::{check_host, Client, Timeouts};
pub use message::{
    ChatEvent, ChatRequest, FinishReason, Role, SafeText, Tool, ToolAnswer, ToolCall, Trace, Turn,
    Usage, WebSource,
};
pub use models::{newest_per_family, Model, ModelCache, ModelList, ProviderKind};
pub use stream::ChatStream;
pub use tv_core::{Secret, UpstreamAuth};

/// One connected account at one AI provider. Cheap to build for each request:
/// connections and short-lived tokens are kept by the [`Client`].
#[async_trait]
pub trait Provider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    /// Checks that the credentials work, before an account is saved.
    async fn verify(&self) -> Result<(), ProviderError>;

    /// Chat models this account can use, from the provider itself when it has
    /// a listing. Never falls back silently: see [`ModelCache`].
    async fn list_models(&self) -> Result<Vec<Model>, ProviderError>;

    /// Where the provider's own API lives, without a final slash. Copilot has
    /// none.
    fn base_url(&self) -> Option<&str>;

    /// The credential for a request built elsewhere, by the gateway: a key, a
    /// token or a signer. Ask again for each request, as tokens and temporary
    /// keys expire. They are kept and renewed by the [`Client`], so this is
    /// usually instant.
    async fn upstream_auth(&self) -> Result<UpstreamAuth, ProviderError>;

    /// Starts a reply. The stream ends with exactly one [`ChatEvent::Done`] or
    /// one error: a connection cut early is never mistaken for a full reply.
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, ProviderError>;
}
