//! Tokens billed by the provider, as it reports them in its replies.

use std::sync::Arc;

use crate::json::Node;

/// What one request cost. Holds no content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub user: String,
    /// `anthropic` or `openai`.
    pub provider: &'static str,
    pub model: String,
    /// Company connection that paid, `None` for a personal account.
    pub connection: Option<String>,
    /// Every input token, including those of the prompt cache.
    pub input_tokens: u64,
    pub output_tokens: u64,
}

pub type UsageLog = Arc<dyn Fn(Usage) + Send + Sync>;

/// Highest counts seen in a reply: streams repeat them as they grow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

impl Tokens {
    pub fn read(&mut self, node: &Node<'_>) {
        let inside = ["message", "response"].into_iter();
        let places = inside.filter_map(|key| node.get(key)).chain([node]);
        for usage in places.filter_map(|place| place.get("usage")) {
            let count = |name: &str| match usage.get(name) {
                Some(Node::Number(number)) => number.value.parse().unwrap_or(0),
                _ => 0_u64,
            };
            let input = [
                "input_tokens",
                "prompt_tokens",
                // Anthropic counts these apart.
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ];
            let input = input.map(count).into_iter().fold(0, u64::saturating_add);
            self.input = self.input.max(input);
            let output = count("output_tokens").max(count("completion_tokens"));
            self.output = self.output.max(output);
        }
    }
}

/// Reports the tokens of a reply once it ends, whatever ends it: a client that
/// leaves in the middle is billed too.
pub struct Meter {
    pub tokens: Tokens,
    pub usage: Usage,
    pub log: UsageLog,
}

impl Drop for Meter {
    fn drop(&mut self) {
        let Tokens { input, output } = self.tokens;
        if input == 0 && output == 0 {
            return;
        }
        let usage = Usage {
            input_tokens: input,
            output_tokens: output,
            ..self.usage.clone()
        };
        let log = Arc::clone(&self.log);
        // The log writes to a disk.
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn_blocking(move || log(usage));
            }
            Err(_) => log(usage),
        }
    }
}
