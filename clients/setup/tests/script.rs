//! The script of the company server, run as an employee does, against a server of one answer.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{json, Value};
use tv_clients::{script, Action, Client, System};

const KEY: &str = "employee-key";
const CLAUDE: &str = r#"{
  // my settings
  "model": "opus",
  "env": {
    "EDITOR": "vim", /* keep, "}" */
    "ANTHROPIC_BASE_URL": "https://old.example.com"
  },
  "permissions": { "allow": ["Bash(ls:*)", "a\"}b"] }
}
"#;
const CODEX: &str = r#"# my settings
model = "gpt-5"   # keep
model_provider = "other" # was here
notes = """
[analytics]
enabled = true
"""

[model_providers.other]
name = "Other"
base_url = "https://old.example.com/v1"

[projects."/home/dev/app"]
trust_level = "trusted"
"#;

/// Answers `/gateway/modes` as the server does, and returns the address of the gateway.
fn server(status: &'static str, modes: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 2048];
            let length = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
            assert!(request.starts_with("get /gateway/modes "), "{request}");
            assert!(request.contains(&format!("x-tokenveil-key: {KEY}")));
            let answer = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{modes}",
                modes.len()
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    format!("http://{address}/gateway")
}

const BOTH: &str = r#"{"anthropic":["company","personal"],"openai":["company","personal"],"connections":{"anthropic":"x"},"refused":{}}"#;

struct Home {
    directory: tempfile::TempDir,
    client: Client,
}

impl Home {
    fn new(client: Client, before: Option<&str>) -> Self {
        let home = Self {
            directory: tempfile::Builder::new()
                .prefix("it's home ")
                .tempdir()
                .unwrap(),
            client,
        };
        home.install_claude("2.1.353");
        if let Some(text) = before {
            fs::create_dir_all(home.file().parent().unwrap()).unwrap();
            fs::write(home.file(), text).unwrap();
        }
        home
    }

    /// A `claude` that only knows its version. The real ones of this machine are out of reach.
    fn install_claude(&self, version: &str) {
        let program = self.directory.path().join("claude");
        fs::write(
            &program,
            format!("#!/bin/sh\necho '{version} (Claude Code)'\n"),
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn file(&self) -> PathBuf {
        self.directory.path().join(match self.client {
            Client::ClaudeCode => ".claude/settings.json",
            Client::Codex => ".codex/config.toml",
        })
    }

    fn read(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }

    fn run(&self, action: Action, gateway: &str, account: &str) -> Output {
        let text = script(self.client, System::Unix, action, Some(gateway)).unwrap();
        Command::new("sh")
            .args(["-c", &text])
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.directory.path().display()),
            )
            .env("HOME", self.directory.path())
            .env("TOKENVEIL_KEY", KEY)
            .env("TOKENVEIL_ACCOUNT", account)
            .output()
            .unwrap()
    }

    fn connect(&self, gateway: &str, account: &str) {
        let done = self.run(Action::Connect, gateway, account);
        assert!(done.status.success(), "{done:?}");
        assert!(!format!("{done:?}").contains(KEY));
    }

    fn disconnect(&self) {
        let done = self.run(Action::Disconnect, "http://127.0.0.1:1/gateway", "");
        assert!(done.status.success(), "{done:?}");
        let left = fs::read_dir(self.file().parent().unwrap()).unwrap();
        let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
        assert!(
            !format!("{left:?}").contains("tokenveil"),
            "left behind: {left:?}"
        );
    }

    /// What the client would read.
    fn settings(&self) -> Value {
        match self.client {
            Client::ClaudeCode => {
                let text = self.read();
                let root = jsonc_parser::cst::CstRootNode::parse(&text, &Default::default());
                root.unwrap().to_serde_value().unwrap()
            }
            Client::Codex => toml::from_str(&self.read()).unwrap(),
        }
    }
}

#[test]
fn the_company_account_is_set_and_taken_back() {
    let gateway = server("200 OK", BOTH);
    for (client, before) in [(Client::ClaudeCode, CLAUDE), (Client::Codex, CODEX)] {
        for before in [None, Some(""), Some(before)] {
            let home = Home::new(client, before);
            home.connect(&gateway, "");
            let now = home.settings();
            match client {
                Client::ClaudeCode => {
                    assert_eq!(
                        now["env"]["ANTHROPIC_BASE_URL"],
                        format!("{gateway}/anthropic")
                    );
                    assert_eq!(now["env"]["ANTHROPIC_API_KEY"], "");
                    assert_eq!(now["skipWebFetchPreflight"], true);
                    let helper = now["apiKeyHelper"].as_str().unwrap();
                    let printed = Command::new("/bin/sh")
                        .args(["-c", helper])
                        .env_clear()
                        .env("HOME", home.directory.path())
                        .output()
                        .unwrap();
                    assert_eq!(String::from_utf8(printed.stdout).unwrap(), KEY);
                }
                Client::Codex => {
                    assert_eq!(now["model_provider"], "tokenveil");
                    let provider = &now["model_providers"]["tokenveil"];
                    assert_eq!(provider["base_url"], format!("{gateway}/openai/v1"));
                    assert_eq!(now["analytics"], json!({"enabled": false}));
                    let args = provider["auth"]["args"].as_array().unwrap();
                    let printed = Command::new(provider["auth"]["command"].as_str().unwrap())
                        .args(args.iter().map(|arg| arg.as_str().unwrap()))
                        .env_clear()
                        .env("HOME", home.directory.path())
                        .output()
                        .unwrap();
                    assert_eq!(String::from_utf8(printed.stdout).unwrap(), KEY);
                }
            }
            if before.is_some_and(|text| !text.is_empty()) {
                let text = home.read();
                for kept in ["my settings", "keep"] {
                    assert!(text.contains(kept), "{text}");
                }
            }
            let key = home.file().with_file_name("tokenveil.key");
            let mode = fs::metadata(key).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);

            // A second time changes nothing, and the way back is still the first file.
            let first = home.read();
            home.connect(&gateway, "company");
            assert_eq!(home.read(), first);
            home.disconnect();
            match before {
                Some(text) => assert_eq!(home.read(), text),
                None => assert!(!home.file().exists()),
            }
        }
    }
}

#[test]
fn what_was_changed_since_is_kept() {
    let gateway = server("200 OK", BOTH);
    for (client, before) in [(Client::ClaudeCode, CLAUDE), (Client::Codex, CODEX)] {
        for before in ["", before] {
            let home = Home::new(client, Some(before));
            let original = home.settings_or_empty();
            home.connect(&gateway, "");
            let added = match client {
                Client::ClaudeCode => home.read().replacen('{', "{\n  \"theme\": \"dark\",", 1),
                Client::Codex => home.read() + "\n[projects.\"/new\"]\ntrust_level = \"trusted\"\n",
            };
            fs::write(home.file(), added).unwrap();
            home.disconnect();
            let mut now = home.settings();
            let map = now.as_object_mut().unwrap();
            match client {
                Client::ClaudeCode => {
                    assert_eq!(map.remove("theme").unwrap(), "dark");
                    if before.is_empty() {
                        assert_eq!(map.remove("env").unwrap(), json!({}));
                    }
                }
                Client::Codex => {
                    let projects = map["projects"].as_object_mut().unwrap();
                    assert!(projects.remove("/new").is_some());
                    if projects.is_empty() {
                        map.remove("projects");
                    }
                }
            }
            assert_eq!(now, original, "{}", home.read());
            assert_eq!(
                home.read().contains("my settings"),
                before.contains("my settings")
            );
        }
    }
}

impl Home {
    fn settings_or_empty(&self) -> Value {
        if self.read().is_empty() {
            json!({})
        } else {
            self.settings()
        }
    }
}

#[test]
fn a_personal_account_keeps_its_own_login() {
    let gateway = server("200 OK", BOTH);
    let home = Home::new(Client::ClaudeCode, Some(CLAUDE));
    home.connect(&gateway, "company");
    home.install_claude("2.1.340");
    let refused = home.run(Action::Connect, &gateway, "personal");
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(said.contains("2.1.341 or later"), "{said}");
    home.install_claude("2.1.341");
    home.connect(&gateway, "personal");
    let now = home.settings();
    assert!(now.get("apiKeyHelper").is_none() && now["env"].get("ANTHROPIC_API_KEY").is_none());
    assert!(now["customHeadersHelper"]
        .as_str()
        .unwrap()
        .contains("tokenveil.key"));
    let key = fs::read_to_string(home.file().with_file_name("tokenveil.key")).unwrap();
    let headers: Value = serde_json::from_str(&key).unwrap();
    assert_eq!(headers, json!({"X-TokenVeil-Key": KEY}));
    home.disconnect();
    assert_eq!(home.read(), CLAUDE);

    let home = Home::new(Client::Codex, Some(CODEX));
    fs::write(
        home.file().with_file_name("auth.json"),
        r#"{"auth_mode": "chatgpt"}"#,
    )
    .unwrap();
    home.connect(&gateway, "personal");
    let provider = &home.settings()["model_providers"]["tokenveil"];
    assert_eq!(provider["base_url"], format!("{gateway}/chatgpt"));
    assert_eq!(provider["requires_openai_auth"], true);
    assert_eq!(provider["http_headers"]["X-TokenVeil-Key"], KEY);
    assert!(provider.get("auth").is_none());
    let mode = fs::metadata(home.file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_refusal_changes_nothing_and_says_why() {
    let company = r#"{"anthropic":["company"],"openai":[],"connections":{},"refused":{}}"#;
    let cases = [
        (
            server("401 Unauthorized", "{}"),
            CLAUDE,
            "",
            "does not accept this key",
        ),
        (
            server("404 Not Found", "{}"),
            CLAUDE,
            "",
            "not a TokenVeil server",
        ),
        (
            "http://127.0.0.1:1/gateway".into(),
            CLAUDE,
            "",
            "does not answer",
        ),
        (
            server("200 OK", company),
            CLAUDE,
            "personal",
            "with the personal account",
        ),
        (
            server("200 OK", BOTH),
            "{ \"env\": 3 }",
            "",
            "cannot be changed safely",
        ),
        (
            server("200 OK", BOTH),
            "{ \"a\": 1",
            "",
            "cannot be changed safely",
        ),
        (
            server("200 OK", BOTH),
            "{} {}",
            "",
            "cannot be changed safely",
        ),
    ];
    for (gateway, before, account, why) in cases {
        let home = Home::new(Client::ClaudeCode, Some(before));
        let done = home.run(Action::Connect, &gateway, account);
        let said = String::from_utf8(done.stderr).unwrap();
        assert!(!done.status.success() && said.contains(why), "{said}");
        assert_eq!(home.read(), before);
        assert!(!home.file().with_file_name("tokenveil.key").exists());
    }
    for before in ["analytics = { enabled = true }", "a = [", "a = \"x"] {
        let home = Home::new(Client::Codex, Some(before));
        let done = home.run(Action::Connect, &server("200 OK", BOTH), "");
        assert!(!done.status.success());
        assert_eq!(home.read(), before);
    }
    // An address without HTTPS is only accepted on the same machine, and none may end the quotes.
    for address in [
        "http://veil.example.com/gateway",
        "https://veil.example.com';id;'/gateway",
        "https://$(id)/gateway",
    ] {
        for system in [System::Unix, System::Windows] {
            assert!(script(Client::Codex, system, Action::Connect, Some(address)).is_err());
        }
    }
    let home = Home::new(Client::Codex, Some(CODEX));
    let text = script(Client::Codex, System::Unix, Action::Connect, None).unwrap();
    let done = Command::new("sh")
        .args(["-c", &text])
        .env("HOME", home.directory.path())
        .output()
        .unwrap();
    assert!(!done.status.success());
    assert!(String::from_utf8(done.stderr).unwrap().contains("https://"));
    assert_eq!(home.read(), CODEX);
}

#[test]
fn no_placeholder_is_left_and_no_key_is_inside() {
    for client in [Client::ClaudeCode, Client::Codex] {
        for system in [System::Unix, System::Windows] {
            for action in [Action::Connect, Action::Disconnect] {
                let text = script(
                    client,
                    system,
                    action,
                    Some("https://veil.example.com/gateway"),
                )
                .unwrap();
                let rest = text.replace("@KEY@", "");
                let left = rest.match_indices('@').find(|(at, _)| {
                    let next = &rest[at + 1..];
                    let name = next.split('@').next().unwrap_or_default();
                    !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
                });
                assert_eq!(left, None);
                assert!(text.contains("https://veil.example.com/gateway"));
            }
        }
    }
}

/// A file that receives the key is private before the key is in it: it takes
/// no rights from the file that it replaces.
#[test]
fn the_key_is_never_in_a_file_that_others_read() {
    let home = Home::new(Client::Codex, Some(CODEX));
    let seen = home.directory.path().join("seen");
    // Says who may read each file that arrives with the key inside.
    let watch = format!(
        "#!/bin/sh\n/bin/mv \"$@\"\nfor last; do :; done\n\
         if grep -q {KEY} \"$last\"; then ls -l \"$last\" | cut -c 1-10 >>\"$HOME/seen\"; fi\n"
    );
    let program = home.directory.path().join("mv");
    fs::write(&program, watch).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let open = |name: &str| {
        let file = home.file().with_file_name(name);
        fs::set_permissions(file, fs::Permissions::from_mode(0o644)).unwrap();
    };
    open("config.toml");
    let gateway = server("200 OK", BOTH);
    home.connect(&gateway, "personal");
    // Again, over files that somebody opened to all since.
    for name in ["config.toml", "tokenveil.key", "tokenveil-written"] {
        open(name);
    }
    home.connect(&gateway, "personal");
    let seen = fs::read_to_string(seen).unwrap();
    assert_eq!(seen, "-rw-------\n".repeat(6), "{seen}");
}

/// A link that leads back to itself is followed for ever.
#[test]
fn a_link_to_itself_is_refused() {
    let home = Home::new(Client::ClaudeCode, None);
    let folder = home.file().parent().unwrap().to_owned();
    fs::create_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink("other.json", folder.join("settings.json")).unwrap();
    std::os::unix::fs::symlink("settings.json", folder.join("other.json")).unwrap();
    let text = script(
        home.client,
        System::Unix,
        Action::Connect,
        Some(&server("200 OK", BOTH)),
    );
    let mut running = Command::new("sh")
        .args(["-c", &text.unwrap()])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home.directory.path())
        .env("TOKENVEIL_KEY", KEY)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while running.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > limit {
            running.kill().unwrap();
            running.wait().unwrap();
            panic!("the script never ends");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let done = running.wait_with_output().unwrap();
    assert!(!done.status.success());
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(said.contains("leads back to itself"), "{said}");
    let left = fs::read_dir(&folder).unwrap().count();
    assert_eq!(left, 2, "nothing is written");
}
