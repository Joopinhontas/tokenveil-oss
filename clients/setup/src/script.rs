//! The setup as a script that the company server hands out, so that employees install nothing.
//!
//! Written for what every workstation already has: `sh`, `awk` and `curl` on macOS and Linux,
//! PowerShell on Windows. The settings are those of [`crate::setup`] and come from the same code.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::connection::{Connection, Key, Mode};
use crate::plan::{render, Setting};
use crate::{claude, codex, Client, Error, System};

/// What the script does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Connect,
    Disconnect,
}

/// Written where the script puts the key, which it asks for.
const ASKED_KEY: &str = "@KEY@";

/// A complete script, without any secret. `gateway` is the address of the company gateway, `None`
/// when it is not protected: the script then says so and changes nothing.
pub fn script(
    client: Client,
    system: System,
    action: Action,
    gateway: Option<&str>,
) -> Result<String, Error> {
    let shown = gateway.unwrap_or("https://tokenveil.invalid/gateway");
    // It is written between quotes, and may come from a header of the request.
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b".:/_-[]".contains(&byte);
    if !shown.bytes().all(is_plain) {
        return Err(Error::Address("unexpected character"));
    }
    let account = |mode| account(client, system, shown, mode);
    let (company, personal) = (account(Mode::Company)?, account(Mode::Personal)?);
    let windows = system == System::Windows;
    let (template, editor) = match (windows, client) {
        (false, Client::ClaudeCode) => (include_str!("script/connect.sh"), JSON_AWK),
        (false, Client::Codex) => (include_str!("script/connect.sh"), TOML_AWK),
        (true, Client::ClaudeCode) => (include_str!("script/connect.ps1"), JSON_PS1),
        (true, Client::Codex) => (include_str!("script/connect.ps1"), TOML_PS1),
    };
    let (variable, folder, name, program, family) = match client {
        Client::ClaudeCode => (
            "CLAUDE_CONFIG_DIR",
            ".claude",
            "settings.json",
            "claude",
            "anthropic",
        ),
        Client::Codex => ("CODEX_HOME", ".codex", "config.toml", "codex", "openai"),
    };
    let directory = format!("${{{variable}:-$HOME/{folder}}}");
    let (prepare, protect) = match (windows, client) {
        (false, Client::ClaudeCode) => (CLAUDE_SH, ""),
        (false, Client::Codex) => (
            CODEX_SH,
            "  if [ \"$account\" = personal ]; then chmod 600 \"$file\"; fi",
        ),
        (true, Client::ClaudeCode) => (CLAUDE_PS1, ""),
        (true, Client::Codex) => (CODEX_PS1, ""),
    };
    let action = match action {
        Action::Connect => "connect",
        Action::Disconnect => "disconnect",
    };
    let values = [
        ("EDITOR", editor.trim_end()),
        ("PREPARE", prepare.trim_end()),
        ("PROTECT", protect),
        ("COMPANY_TABLES", &company.tables),
        ("PERSONAL_TABLES", &personal.tables),
        ("COMPANY", &settings(&company.lines, &personal.lines)),
        ("PERSONAL", &settings(&personal.lines, &company.lines)),
        ("CLIENT", &client.to_string()),
        ("ID", client.id()),
        ("GATEWAY", gateway.unwrap_or_default()),
        ("ACTION", action),
        ("DIRECTORY", &directory),
        ("VARIABLE", variable),
        ("FOLDER", folder),
        ("NAME", name),
        ("PROGRAM", program),
        ("FAMILY", family),
    ];
    let mut script = template.to_owned();
    for (name, value) in values {
        script = script.replace(&format!("@{name}@"), value);
    }
    Ok(script)
}

const JSON_AWK: &str = include_str!("script/json.awk");
const TOML_AWK: &str = include_str!("script/toml.awk");
const JSON_PS1: &str = include_str!("script/json.ps1");
const TOML_PS1: &str = include_str!("script/toml.ps1");

const CLAUDE_SH: &str = r#"  if [ "$account" = personal ]; then
    version=$(claude --version 2>/dev/null || true)
    if [ -n "$version" ] && ! printf '%s\n' "$version" |
      awk -F '[. ]' '{ exit !($1 * 1000000 + $2 * 1000 + $3 >= 2001341) }'; then
      stop "your own account needs Claude Code 2.1.341 or later, and you have $version. Run: claude update"
    fi
    printf '{"X-TokenVeil-Key":"%s"}' "$key" >"$work/key"
  else
    printf '%s' "$key" >"$work/key"
  fi
"#;

const CODEX_SH: &str = r#"  printf '%s' "$key" >"$work/key"
  if [ "$account" = personal ]; then
    # A ChatGPT plan has another address than an API key. Only the kind of login is read.
    path=openai/v1
    # The key is written in the file itself.
    private=yes
    if grep -q '"auth_mode"[[:space:]]*:[[:space:]]*"chatgpt"' "$directory/auth.json" 2>/dev/null; then path=chatgpt; fi
    tables personal | KEY=$key LOGIN=$path awk '{
      gsub(/@KEY@/, ENVIRON["KEY"])
      if (/^base_url/) sub(/openai\/v1/, ENVIRON["LOGIN"])
      print
    }' >"$work/tables"
  fi
"#;

const CLAUDE_PS1: &str = r#"$secret = $key
if ($account -eq 'personal') {
  if (Get-Command claude -ErrorAction SilentlyContinue) {
    $version = "$(claude --version)"
    if ($version -match '^(\d+)\.(\d+)\.(\d+)' -and [version]$Matches[0] -lt [version]'2.1.341') {
      Stop-Here "your own account needs Claude Code 2.1.341 or later, and you have $version. Run: claude update"
    }
  }
  $secret = '{"X-TokenVeil-Key":"' + $key + '"}'
}
"#;

const CODEX_PS1: &str = r#"$secret = $key
if ($account -eq 'personal') {
  # A ChatGPT plan has another address than an API key. Only the kind of login is read.
  if ((Read-Text (Join-Path $folder 'auth.json')) -match '"auth_mode"\s*:\s*"chatgpt"') {
    $block = $block.Replace('/openai/v1"', '/chatgpt"')
  }
  $block = $block.Replace('@KEY@', $key)
}
"#;

struct Account {
    /// Path and value, as written in the file.
    lines: Vec<(String, String)>,
    /// Tables of the provider, for Codex.
    tables: String,
}

fn account(client: Client, system: System, gateway: &str, mode: Mode) -> Result<Account, Error> {
    let connection = Connection::new(gateway, mode, Some(Key::new(ASKED_KEY)?))?;
    let (wanted, own): (Vec<Setting>, Vec<Setting>) = match client {
        Client::ClaudeCode => (claude::shared(&connection, system), Vec::new()),
        Client::Codex => codex::shared(&connection, system)
            .into_iter()
            .partition(|setting| setting.path[0] != "model_providers"),
    };
    Ok(Account {
        lines: wanted
            .iter()
            .map(|setting| (setting.path.join("."), setting.value.to_string()))
            .collect(),
        tables: if own.is_empty() {
            String::new()
        } else {
            render(client, &own)?.trim_end().to_owned()
        },
    })
}

/// One line for each setting, then one without a value for each setting of the other account.
fn settings(wanted: &[(String, String)], other: &[(String, String)]) -> String {
    let known: BTreeSet<_> = wanted.iter().map(|(path, _)| path).collect();
    let mut lines = String::new();
    for (path, value) in wanted {
        let _ = writeln!(lines, "{path}\t{value}");
    }
    for (path, _) in other.iter().filter(|(path, _)| !known.contains(path)) {
        let _ = writeln!(lines, "{path}\t");
    }
    lines.trim_end_matches('\n').to_owned()
}
