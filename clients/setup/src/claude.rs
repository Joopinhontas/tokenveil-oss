//! Claude Code: `~/.claude/settings.json`.
//!
//! The credential comes from a helper command, not from a variable in `env`: variables are
//! inherited by every command the agent runs, so a plain `env` would print the key to the model.

use serde_json::json;

use crate::connection::{Connection, Mode, KEY_HEADER};
use crate::environment::KEY_FILE;
use crate::plan::Setting;
use crate::{Client, Error, System};

/// Local credentials win over the helper: an empty value switches them off.
const OTHER_CREDENTIALS: [&str; 3] = [
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
];

/// Variables that send model calls to a cloud provider and ignore the base URL.
pub(crate) const BYPASSES: [&str; 6] = [
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_MANTLE",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
];

pub(crate) const BASE_URL: [&str; 2] = ["env", "ANTHROPIC_BASE_URL"];

/// `read_secret` is the command that prints the key file.
pub(crate) fn settings(connection: &Connection, read_secret: &str) -> Vec<Setting> {
    let mut settings = vec![Setting::new(
        &BASE_URL,
        connection.url("anthropic"),
        "send model calls through TokenVeil",
    )];
    match connection.mode {
        Mode::Company => {
            settings.push(Setting::new(
                &["apiKeyHelper"],
                read_secret,
                "authenticate with your TokenVeil key",
            ));
            settings.extend(OTHER_CREDENTIALS.map(|name| {
                Setting::new(
                    &["env", name],
                    "",
                    "never use a personal credential instead",
                )
            }));
            // Claude Code 2.1.285 sends what the helper prints to api.anthropic.com as well, to
            // read account settings. Nothing tells the helper which host its answer is for.
            settings.push(Setting::new(
                &["env", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"],
                "1",
                "some versions send your TokenVeil key to the provider's own site",
            ));
        }
        Mode::Personal => settings.push(Setting::new(
            &["customHeadersHelper"],
            read_secret,
            "add your TokenVeil key next to your own login",
        )),
        Mode::Local => {}
    }
    let off = [
        ("DISABLE_TELEMETRY", "1", "no usage events to the provider"),
        (
            "DISABLE_ERROR_REPORTING",
            "1",
            "no crash reports to a third party",
        ),
        (
            "DISABLE_FEEDBACK_COMMAND",
            "1",
            "/feedback uploads the real conversation",
        ),
        (
            "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY",
            "1",
            "the survey can upload the conversation",
        ),
        (
            "CLAUDE_CODE_DISABLE_ARTIFACT",
            "1",
            "artifacts are published outside the gateway",
        ),
        (
            "ENABLE_CLAUDEAI_MCP_SERVERS",
            "false",
            "claude.ai connectors bypass the gateway",
        ),
    ];
    settings.extend(off.map(|(name, value, why)| Setting::new(&["env", name], value, why)));
    settings.push(Setting::new(
        &["skipWebFetchPreflight"],
        true,
        "this check sends host names to the provider",
    ));
    settings
}

/// The command that prints the key file of one person, whose path is known.
pub(crate) fn read_command(file: &str) -> String {
    match System::HERE {
        System::Unix => format!("/bin/cat '{}'", file.replace('\'', r"'\''")),
        // Claude Code runs it with `cmd` there.
        System::Windows => format!("type \"{file}\""),
    }
}

/// What the helper prints: the key itself, or a JSON object of headers.
pub(crate) fn secret(connection: &Connection) -> Option<String> {
    let key = connection.key.as_ref()?.expose();
    Some(match connection.mode {
        Mode::Personal => json!({ KEY_HEADER: key }).to_string(),
        _ => key.to_owned(),
    })
}

/// The same settings for any user of a workstation: each reads the key of his own folder.
pub(crate) fn shared(connection: &Connection, system: System) -> Vec<Setting> {
    let read_secret = match system {
        System::Unix => {
            format!("/bin/cat \"${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}/{KEY_FILE}\"")
        }
        // Claude Code runs it with `cmd` there.
        System::Windows => format!("type \"%USERPROFILE%\\.claude\\{KEY_FILE}\""),
    };
    settings(connection, &read_secret)
}

/// Content of `managed-settings.json`: the user settings, plus a lock on the address.
///
/// The key stays personal: each employee still connects once.
pub fn managed(connection: &Connection, system: System) -> Result<String, Error> {
    let mut wanted = vec![Setting::new(
        &["allowedProviders"],
        json!(["customEndpoint"]),
        "refuse any other address",
    )];
    wanted.extend(shared(connection, system));
    crate::plan::render(Client::ClaudeCode, &wanted)
}
