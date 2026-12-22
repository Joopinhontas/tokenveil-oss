//! Transparent gateway between coding agents and their AI provider.
//!
//! Claude Code and Codex use it as their base URL. Sensitive values in the
//! whole request are replaced by tokens, and restored in the reply. See
//! `docs/gateway.md` for the guarantees and their limits.

mod access;
mod body;
mod cache;
mod conversation;
mod headers;
mod inbound;
mod json;
mod mask;
mod outbound;
mod program;
mod provider;
mod refusal;
mod server;
mod shape;
mod sse;
mod state;
mod stream;
mod usage;

pub use headers::KEY_HEADER;
pub use provider::{Provider, UpstreamError, Upstreams};
pub use server::router;
pub use state::{GatewayConfig, GatewayError, GatewayState, InCommands};
pub use usage::Usage;
