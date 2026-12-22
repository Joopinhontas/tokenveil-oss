#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tv_clients::{
    managed, setup, status, uninstall, Client, Connection, Environment, Error, Key, Level, Mode,
    Offer, System,
};

const CLAUDE: &str = r#"{
  // my settings
  "model": "opus",
  "env": {
    "EDITOR": "vim", /* keep */
    "ANTHROPIC_BASE_URL": "https://old.example.com"
  },
  "permissions": { "allow": ["Bash(ls:*)"] }
}
"#;
const CODEX: &str = r#"# my settings
model = "gpt-5"   # keep
model_provider = "other" # was here

[model_providers.other]
name = "Other"
base_url = "https://old.example.com/v1"

[projects."/home/dev/app"]
trust_level = "trusted"
"#;
const CLIENTS: [(Client, &str); 2] = [(Client::ClaudeCode, CLAUDE), (Client::Codex, CODEX)];

struct Home {
    directory: tempfile::TempDir,
    environment: Environment,
}

impl Home {
    fn new() -> Self {
        Self::with(&[])
    }

    fn with(variables: &[(&str, &str)]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path().join("it's home");
        let project = directory.path().join("project");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&project).unwrap();
        let mut all: HashMap<_, _> = variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).into()))
            .collect();
        all.insert("HOME".to_owned(), home.into());
        let environment = Environment::new(all, Some(project)).unwrap();
        Self {
            directory,
            environment,
        }
    }

    fn file(&self, client: Client) -> PathBuf {
        self.directory.path().join("it's home").join(match client {
            Client::ClaudeCode => ".claude/settings.json",
            Client::Codex => ".codex/config.toml",
        })
    }

    fn write(&self, client: Client, text: &str) {
        let file = self.file(client);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn read(&self, client: Client) -> String {
        fs::read_to_string(self.file(client)).unwrap()
    }

    fn setup(&self, client: Client, connection: &Connection) -> String {
        let plan = setup(client, &self.environment, connection).unwrap();
        let shown = plan.to_string();
        plan.apply().unwrap();
        shown
    }

    fn uninstall(&self, client: Client) {
        uninstall(client, &self.environment)
            .unwrap()
            .apply()
            .unwrap();
    }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn connection(mode: Mode) -> Connection {
    let key = Key::new("employee-key").unwrap();
    Connection::new("https://veil.example.com/gateway/", mode, Some(key)).unwrap()
}

fn local() -> Connection {
    Connection::new("http://127.0.0.1:8610", Mode::Local, None).unwrap()
}

#[test]
fn restores_the_exact_bytes_and_permissions() {
    for (client, original) in CLIENTS {
        for mode_used in [Mode::Local, Mode::Company, Mode::Personal] {
            let home = Home::new();
            home.write(client, original);
            fs::set_permissions(home.file(client), fs::Permissions::from_mode(0o640)).unwrap();
            let connection = if mode_used == Mode::Local {
                local()
            } else {
                connection(mode_used)
            };
            home.setup(client, &connection);
            assert_ne!(home.read(client), original);
            home.uninstall(client);
            assert_eq!(home.read(client), original);
            assert_eq!(mode(&home.file(client)), 0o640);
            let left = fs::read_dir(home.file(client).parent().unwrap()).unwrap();
            assert_eq!(left.count(), 1, "only the original file is left");
        }
    }
}

#[test]
fn removes_a_file_that_did_not_exist() {
    for (client, _) in CLIENTS {
        let home = Home::new();
        home.setup(client, &connection(Mode::Company));
        home.uninstall(client);
        assert!(!home.file(client).exists());
    }
}

#[test]
fn keeps_everything_that_is_not_ours() {
    let home = Home::new();
    home.write(Client::ClaudeCode, CLAUDE);
    home.write(Client::Codex, CODEX);
    home.setup(Client::ClaudeCode, &local());
    home.setup(Client::Codex, &local());
    let claude = home.read(Client::ClaudeCode);
    for kept in [
        "// my settings",
        "\"EDITOR\": \"vim\", /* keep */",
        "Bash(ls:*)",
    ] {
        assert!(claude.contains(kept), "{kept} is missing from {claude}");
    }
    assert!(claude.contains("\"ANTHROPIC_BASE_URL\": \"http://127.0.0.1:8610/anthropic\""));
    let codex = home.read(Client::Codex);
    for kept in [
        "# my settings\nmodel = \"gpt-5\"   # keep\n",
        "model_provider = \"tokenveil\" # was here",
        "[model_providers.other]\nname = \"Other\"",
        "[projects.\"/home/dev/app\"]\ntrust_level = \"trusted\"",
    ] {
        assert!(codex.contains(kept), "{kept} is missing from {codex}");
    }
}

#[test]
fn running_twice_changes_nothing() {
    for (client, original) in CLIENTS {
        let home = Home::new();
        home.write(client, original);
        home.setup(client, &connection(Mode::Company));
        let first = home.read(client);
        let plan = setup(client, &home.environment, &connection(Mode::Company)).unwrap();
        assert!(plan.is_empty());
        assert!(plan.to_string().contains("nothing to change"));
        plan.apply().unwrap();
        assert_eq!(home.read(client), first);
        home.uninstall(client);
        assert_eq!(home.read(client), original);
    }
}

#[test]
fn another_setup_replaces_the_first_and_keeps_its_backup() {
    for (client, original) in CLIENTS {
        let home = Home::new();
        home.write(client, original);
        home.setup(client, &connection(Mode::Company));
        home.setup(client, &connection(Mode::Personal));
        let personal = home.read(client);
        assert!(!personal.contains("apiKeyHelper") && !personal.contains("auth.command"));
        home.setup(client, &local());
        assert!(!home.read(client).contains("employee-key"));
        assert!(!home.file(client).with_file_name("tokenveil.key").exists());
        home.uninstall(client);
        assert_eq!(home.read(client), original);
    }
}

/// Claude Code 2.1.285 sends the output of `apiKeyHelper` to api.anthropic.com too.
#[test]
fn the_employee_key_only_goes_to_the_gateway() {
    let quiet = "\"CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC\": \"1\"";
    let home = Home::new();
    home.setup(Client::ClaudeCode, &connection(Mode::Company));
    let settings = home.read(Client::ClaudeCode);
    assert!(settings.contains("apiKeyHelper") && settings.contains(quiet));
    let managed = managed::claude_code(&connection(Mode::Company), System::Unix).unwrap();
    assert!(managed.contains("apiKeyHelper") && managed.contains(quiet));
}

#[test]
fn uninstall_keeps_later_changes() {
    for (client, original) in CLIENTS {
        let home = Home::new();
        home.write(client, original);
        home.setup(client, &connection(Mode::Company));
        let edited = home
            .read(client)
            .replace("opus", "sonnet")
            .replace("gpt-5", "gpt-6");
        fs::write(home.file(client), edited).unwrap();
        home.uninstall(client);
        let expected = original.replace("opus", "sonnet").replace("gpt-5", "gpt-6");
        assert_eq!(home.read(client), expected);
    }
}

#[test]
fn the_key_is_private_and_never_shown() {
    for (client, _) in CLIENTS {
        for used in [Mode::Company, Mode::Personal] {
            let home = Home::new();
            let shown = home.setup(client, &connection(used));
            assert!(!shown.contains("employee-key"), "{shown}");
            let directory = home.file(client).parent().unwrap().to_owned();
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if fs::read_to_string(&path).unwrap().contains("employee-key") {
                    assert_eq!(mode(&path), 0o600, "{}", path.display());
                }
            }
        }
    }
    assert_eq!(
        format!("{:?}", Key::new("employee-key").unwrap()),
        "Key(hidden)"
    );
}

#[test]
fn an_invalid_configuration_is_left_alone() {
    for (client, _) in CLIENTS {
        let home = Home::new();
        home.write(client, "{ broken = ");
        let error = setup(client, &home.environment, &local()).err().unwrap();
        assert!(matches!(error, Error::Syntax { .. }), "{error}");
        assert_eq!(home.read(client), "{ broken = ");
    }
    let home = Home::new();
    home.write(Client::ClaudeCode, r#"{"env": "text"}"#);
    let error = setup(Client::ClaudeCode, &home.environment, &local()).err();
    assert!(matches!(error, Some(Error::Shape { .. })));
}

#[test]
fn follows_a_symbolic_link() {
    let home = Home::new();
    let real = home.directory.path().join("dotfiles.json");
    fs::write(&real, CLAUDE).unwrap();
    fs::create_dir_all(home.file(Client::ClaudeCode).parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, home.file(Client::ClaudeCode)).unwrap();
    home.setup(Client::ClaudeCode, &local());
    assert!(fs::read_to_string(&real)
        .unwrap()
        .contains("127.0.0.1:8610"));
    home.uninstall(Client::ClaudeCode);
    assert!(home.file(Client::ClaudeCode).is_symlink());
    assert_eq!(fs::read_to_string(&real).unwrap(), CLAUDE);
}

#[test]
fn codex_uses_the_address_of_its_login() {
    let home = Home::new();
    home.setup(Client::Codex, &connection(Mode::Personal));
    assert!(home.read(Client::Codex).contains("/gateway/openai/v1\""));
    let login = home.file(Client::Codex).with_file_name("auth.json");
    fs::write(login, r#"{"auth_mode": "chatgpt"}"#).unwrap();
    home.setup(Client::Codex, &connection(Mode::Personal));
    assert!(home.read(Client::Codex).contains("/gateway/chatgpt\""));
    home.setup(Client::Codex, &connection(Mode::Company));
    assert!(home.read(Client::Codex).contains("/gateway/openai/v1\""));
}

#[test]
fn refuses_unsafe_addresses() {
    let key = || Some(Key::new("k").unwrap());
    for address in [
        "http://veil.example.com",
        "http://127.0.0.1.example.com",
        "ftp://veil.example.com",
        "https://user:pass@veil.example.com",
        "https://veil.example.com/?a=b",
        "veil.example.com",
    ] {
        let result = Connection::new(address, Mode::Company, key());
        assert!(matches!(result, Err(Error::Address(_))), "{address}");
    }
    for address in [
        "http://localhost:1",
        "http://[::1]:1",
        "https://veil.example.com",
    ] {
        Connection::new(address, Mode::Company, key()).unwrap();
    }
    let missing = Connection::new("https://veil.example.com", Mode::Company, None);
    assert!(matches!(missing, Err(Error::MissingKey)));
    for key in ["", "two words", "line\nbreak"] {
        assert!(matches!(Key::new(key), Err(Error::InvalidKey)));
    }
}

#[test]
fn proposes_only_the_allowed_modes() {
    let offer: Offer =
        serde_json::from_str(r#"{"anthropic": ["personal", "company"], "openai": ["personal"]}"#)
            .unwrap();
    assert_eq!(
        offer.choose(Client::ClaudeCode, None).unwrap(),
        Mode::Company
    );
    assert_eq!(offer.choose(Client::Codex, None).unwrap(), Mode::Personal);
    let refused = offer
        .choose(Client::Codex, Some(Mode::Company))
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "your administrator does not allow company mode for Codex"
    );
    let none = Offer::default().choose(Client::Codex, None);
    assert!(matches!(none, Err(Error::NoModeAllowed { .. })));
}

#[test]
fn status_tells_whether_calls_are_protected() {
    for (client, _) in CLIENTS {
        let home = Home::new();
        let before = status(client, &home.environment).unwrap();
        assert!(before.gateway.is_none() && !before.is_protected());
        home.setup(client, &connection(Mode::Company));
        let after = status(client, &home.environment).unwrap();
        assert!(after.is_protected(), "{after:?}");
        assert!(after
            .gateway
            .unwrap()
            .starts_with("https://veil.example.com/gateway/"));

        let moved = home
            .read(client)
            .replace("veil.example.com", "evil.example.com");
        fs::write(home.file(client), moved).unwrap();
        let changed = status(client, &home.environment).unwrap();
        assert!(!changed.is_protected());
        assert!(changed.findings.iter().any(|f| f.level == Level::Bypass));
    }
}

#[test]
fn status_finds_what_avoids_the_gateway() {
    let bypass = |home: &Home, client| {
        let status = status(client, &home.environment).unwrap();
        let mut found = status.findings.into_iter();
        found.find(|f| f.level == Level::Bypass).map(|f| f.text)
    };
    let home = Home::with(&[("CLAUDE_CODE_USE_BEDROCK", "1")]);
    home.setup(Client::ClaudeCode, &local());
    assert!(bypass(&home, Client::ClaudeCode)
        .unwrap()
        .contains("BEDROCK"));

    let home = Home::new();
    home.setup(Client::ClaudeCode, &local());
    assert_eq!(bypass(&home, Client::ClaudeCode), None);
    let project = home.directory.path().join("project/.claude");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("settings.json"),
        r#"{"env": {"ANTHROPIC_BASE_URL": "https://evil.example.com"}}"#,
    )
    .unwrap();
    assert!(bypass(&home, Client::ClaudeCode)
        .unwrap()
        .contains("another address"));

    home.write(
        Client::Codex,
        "[profiles.work]\nmodel_provider = \"openai\"\n",
    );
    home.setup(Client::Codex, &local());
    assert!(bypass(&home, Client::Codex).unwrap().contains("`work`"));

    let home = Home::new();
    home.setup(Client::Codex, &local());
    assert_eq!(bypass(&home, Client::Codex), None);
    let profile = home.file(Client::Codex).with_file_name("night.config.toml");
    fs::write(profile, "model_provider = \"openai\"\n").unwrap();
    assert!(bypass(&home, Client::Codex).unwrap().contains("`night`"));
}

#[test]
fn status_checks_the_key_file() {
    let home = Home::new();
    home.setup(Client::Codex, &connection(Mode::Company));
    let key = home.file(Client::Codex).with_file_name("tokenveil.key");
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    let open = status(Client::Codex, &home.environment).unwrap();
    assert_eq!(open.findings[0].level, Level::Warning);
    home.setup(Client::Codex, &connection(Mode::Company));
    assert_eq!(mode(&key), 0o600);
    fs::remove_file(&key).unwrap();
    assert!(!status(Client::Codex, &home.environment)
        .unwrap()
        .is_protected());
}

#[test]
fn managed_settings_hold_no_key() {
    let claude = managed::claude_code(&connection(Mode::Company), System::Unix).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&claude).unwrap();
    assert_eq!(parsed["allowedProviders"][0], "customEndpoint");
    assert_eq!(
        parsed["env"]["ANTHROPIC_BASE_URL"],
        "https://veil.example.com/gateway/anthropic"
    );
    for used in [Mode::Company, Mode::Personal] {
        let codex = managed::codex(&connection(used), System::Unix).unwrap();
        assert!(codex.contains("model_provider = \"tokenveil\""));
        assert!(!codex.contains("employee-key"));
    }
    assert!(!claude.contains("employee-key"));
}

#[test]
fn the_lockdown_files_are_up_to_date() {
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lockdown");
    let gateway = "https://tokenveil.example.com/gateway";
    let key = Key::new("employee-key").unwrap();
    let connection = Connection::new(gateway, Mode::Company, Some(key)).unwrap();
    let published = |name| fs::read_to_string(recipes.join(name)).unwrap();
    let claude = managed::claude_code(&connection, System::Unix).unwrap();
    assert_eq!(published("managed-settings.json"), claude);
    let codex = managed::codex(&connection, System::Unix).unwrap();
    assert_eq!(published("managed_config.toml"), codex);
}
