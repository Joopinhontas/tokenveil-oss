//! Typed configuration. Each field of [`Config`] is one setting, readable from
//! an environment variable (`TOKENVEIL_` followed by the field name in capitals)
//! or from the configuration file (the field name). The environment wins over
//! the file, and both win over the administration pages.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use ipnet::IpNet;
use serde::de::DeserializeOwned;
use serde::Serialize;
use tv_core::AdmissionLimits;
use tv_engine::Level;
use tv_providers::ProviderKind;
use tv_server::{FirstAdmin, ImposedSettings, LdapSettings, OidcSettings, Secret, MASTER_KEY};

use crate::logging::{LogFormat, LogLevel};

const PREFIX: &str = "TOKENVEIL_";
/// Path of the configuration file. Not a setting: it cannot be set in the file.
pub const CONFIG_VARIABLE: &str = "TOKENVEIL_CONFIG";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{setting} ({origin}) is not valid: expected {expected}")]
    Invalid {
        setting: String,
        origin: String,
        expected: &'static str,
    },
    #[error("{name} ({origin}) is not a setting of this version{}", hint(.suggestion))]
    Unknown {
        name: String,
        origin: String,
        suggestion: Option<String>,
    },
    #[error("{file} and {plain} are both set: keep only one of them")]
    Twice { plain: String, file: String },
    #[error("{setting}: cannot read {}: {reason}", .path.display())]
    Unreadable {
        setting: String,
        path: PathBuf,
        reason: std::io::Error,
    },
    #[error("configuration file {} is not valid TOML, line {line}", .path.display())]
    Syntax { path: PathBuf, line: usize },
    #[error("{first} and {second} go together: set both or neither")]
    Incomplete {
        first: &'static str,
        second: &'static str,
    },
}

fn hint(suggestion: &Option<String>) -> String {
    match suggestion {
        Some(name) => format!(", did you mean {name}?"),
        None => ": remove it, or see docs/configuration.md".to_owned(),
    }
}

/// How one setting is read from text. `EXPECTED` completes the sentence
/// "is not valid: expected ...".
trait Value: Sized {
    const EXPECTED: &'static str;
    /// Secrets can also be read from the file named by `<SETTING>_FILE`.
    const SECRET: bool = false;
    fn parse(text: &str) -> Option<Self>;
}

impl Value for SocketAddr {
    const EXPECTED: &'static str = "an address and a port, such as 0.0.0.0:8500";
    fn parse(text: &str) -> Option<Self> {
        Self::from_str(text).ok()
    }
}

impl Value for PathBuf {
    const EXPECTED: &'static str = "a path";
    fn parse(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| text.into())
    }
}

impl Value for String {
    const EXPECTED: &'static str = "a value that is not empty";
    fn parse(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// Values separated by commas.
impl<T: Value> Value for Vec<T> {
    const EXPECTED: &'static str = T::EXPECTED;
    fn parse(text: &str) -> Option<Self> {
        text.split(',').map(|item| T::parse(item.trim())).collect()
    }
}

impl Value for IpNet {
    const EXPECTED: &'static str =
        "networks separated by commas, such as 10.0.0.0/8,192.168.1.2/32";
    fn parse(text: &str) -> Option<Self> {
        Self::from_str(text).ok()
    }
}

impl Value for Secret {
    const EXPECTED: &'static str = "a value that is not empty";
    const SECRET: bool = true;
    fn parse(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self::new(text))
    }
}

impl Value for LdapSettings {
    const EXPECTED: &'static str = "the JSON document described in docs/install/ldap.md";
    const SECRET: bool = true;
    fn parse(text: &str) -> Option<Self> {
        document(text).filter(Self::has_valid_delays)
    }
}

impl Value for OidcSettings {
    const EXPECTED: &'static str = "the JSON document described in docs/install/sso.md";
    const SECRET: bool = true;
    fn parse(text: &str) -> Option<Self> {
        document(text).filter(Self::has_valid_delays)
    }
}

/// Reads a document whose fields are all optional. A misspelt one must not be
/// ignored: without its required group, a directory lets everyone in.
fn document<T: Default + Serialize + DeserializeOwned>(text: &str) -> Option<T> {
    let given: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).ok()?;
    let known = serde_json::to_value(T::default()).ok()?;
    let complete = given.keys().all(|name| known.get(name).is_some());
    complete
        .then(|| serde_json::from_value(given.into()).ok())
        .flatten()
}

/// Providers for which employees may use an account of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalAccounts(Vec<String>);

impl Value for PersonalAccounts {
    const EXPECTED: &'static str =
        "none, or a list among claude, openai, gemini, mistral, azure, bedrock and vertex";
    fn parse(text: &str) -> Option<Self> {
        if text == "none" {
            return Some(Self(Vec::new()));
        }
        let allowed = |name: &str| {
            ProviderKind::ALL
                .into_iter()
                .filter(|kind| !matches!(kind, ProviderKind::Copilot | ProviderKind::Local))
                .any(|kind| kind.id() == name)
        };
        text.split(',')
            .map(str::trim)
            .map(|name| allowed(name).then(|| name.to_owned()))
            .collect::<Option<_>>()
            .map(Self)
    }
}

impl Value for usize {
    const EXPECTED: &'static str = "a whole number";
    fn parse(text: &str) -> Option<Self> {
        text.parse().ok()
    }
}

impl Value for bool {
    const EXPECTED: &'static str = "true or false";
    fn parse(text: &str) -> Option<Self> {
        text.parse().ok()
    }
}

impl Value for LogFormat {
    const EXPECTED: &'static str = "text or json";
    fn parse(text: &str) -> Option<Self> {
        match text {
            "text" => Some(Self::Text),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

impl Value for Level {
    const EXPECTED: &'static str = "light, default or maximum";
    fn parse(text: &str) -> Option<Self> {
        text.parse().ok()
    }
}

impl Value for LogLevel {
    const EXPECTED: &'static str = "error, warn, info or debug";
    fn parse(text: &str) -> Option<Self> {
        match text {
            "error" => Some(Self::Error),
            "warn" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            _ => None,
        }
    }
}

impl<T: Value> Value for Option<T> {
    const EXPECTED: &'static str = T::EXPECTED;
    const SECRET: bool = T::SECRET;
    fn parse(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(None);
        }
        T::parse(text).map(Some)
    }
}

/// Description of one setting, for error messages and for the documentation.
struct Setting {
    name: &'static str,
    expected: &'static str,
    secret: bool,
    #[cfg(test)]
    default: &'static str,
    #[cfg(test)]
    help: &'static str,
}

impl Setting {
    fn variable(&self) -> String {
        format!("{PREFIX}{}", self.name.to_ascii_uppercase())
    }
}

macro_rules! settings {
    ($( $(#[doc = $help:literal])+ $name:ident: $type:ty = $default:literal; )+) => {
        #[derive(Debug, Clone)]
        pub struct Config {
            $( $(#[doc = $help])+ pub $name: $type, )+
        }

        const SETTINGS: &[Setting] = &[$(
            Setting {
                name: stringify!($name),
                expected: <$type as Value>::EXPECTED,
                secret: <$type as Value>::SECRET,
                #[cfg(test)]
                default: $default,
                #[cfg(test)]
                help: concat!($($help),+),
            },
        )+];

        impl Config {
            fn from_sources(sources: &Sources) -> Result<Self, ConfigError> {
                Ok(Self { $( $name: sources.get(stringify!($name), $default)?, )+ })
            }
        }
    };
}

settings! {
    /// Directory of the database, the generated master key and the backups. The image uses `/data`.
    data_dir: PathBuf = "data";
    /// Address and port of the web server. The image uses `0.0.0.0:8500`.
    listen: SocketAddr = "127.0.0.1:8500";
    /// File holding the master key, for a key kept outside the data directory. Generated in the data directory when not set.
    master_key_file: Option<PathBuf> = "";
    /// Certificate chain in PEM format, to serve HTTPS directly.
    tls_cert_file: Option<PathBuf> = "";
    /// Private key of the certificate, in PEM format.
    tls_key_file: Option<PathBuf> = "";
    /// Address typed by the employees, such as `https://ai.example.com`. Needed for single sign-on, and to check HTTPS.
    public_url: Option<String> = "";
    /// Networks of the reverse proxies whose `X-Forwarded-*` headers are believed. When not set: this machine and, in a container, the containers of its networks. A proxy on another machine must be named here.
    trusted_proxies: Option<Vec<IpNet>> = "";
    /// First administrator, created at the first start instead of showing a setup code.
    admin_username: Option<String> = "";
    /// Password of the first administrator.
    admin_password: Option<Secret> = "";
    /// Contract of the company with its AI provider, as a JSON document. See [Company contract](install/company-contract.md).
    company_connection: Option<Secret> = "";
    /// Providers for which employees may use an account of their own, such as `claude,openai`, or `none`.
    personal_accounts: Option<PersonalAccounts> = "";
    /// Directory of the employees, as a JSON document. See [LDAP and Active Directory](install/ldap.md).
    ldap: Option<LdapSettings> = "";
    /// Single sign-on, as a JSON document. See [Single sign-on](install/sso.md).
    oidc: Option<OidcSettings> = "";
    /// Directory of the detection models. Found without it in the image, and when `models` is next to the program.
    models_dir: Option<PathBuf> = "";
    /// `light` leaves out the large model that looks again where a name may have been missed: 340 MB less to load, and more names left in clear. `maximum` has it read everything, about three times slower for little more.
    detection: Level = "default";
    /// Directory of the Python that the browsers of the employees run. Found without it in the image, and when `python` is next to the program. Without those files, code cannot be run: see [Tools](tools.md).
    python_dir: Option<PathBuf> = "";
    /// Read files even where the system cannot isolate their reader (Linux before 5.13, or a container without Landlock and seccomp). A hostile file could then reach the data and the master key. Files are refused there otherwise.
    allow_unisolated_files: bool = "false";
    /// Bytes of new text from which an analysis is large: it then waits for one of `heavy_analyses` places, and the request is refused with 503 and `Retry-After` when none comes within a minute. Texts already analysed do not count. 131072 (128 KiB) when not set.
    heavy_analysis_bytes: Option<usize> = "";
    /// Large analyses at the same time, chat, files and gateway together. Each one takes up to four processors and a few hundred megabytes. One for four processors, between 1 and 4, when not set.
    heavy_analyses: Option<usize> = "";
    /// `text` for people, `json` for a log collector.
    log_format: LogFormat = "text";
    /// `error`, `warn`, `info` or `debug`. No level ever prints a sensitive value.
    log_level: LogLevel = "info";
}

/// Text of every setting found, before typing.
struct Sources {
    values: BTreeMap<String, (String, String)>,
}

impl Sources {
    fn get<T: Value>(&self, name: &str, default: &str) -> Result<T, ConfigError> {
        let (text, setting, origin) = match self.values.get(name) {
            Some((text, origin)) => (text.as_str(), setting_label(name, origin), origin.as_str()),
            None => (default, name.to_owned(), "default"),
        };
        T::parse(text).ok_or_else(|| ConfigError::Invalid {
            setting,
            origin: origin.to_owned(),
            expected: T::EXPECTED,
        })
    }
}

const FROM_ENVIRONMENT: &str = "environment";

fn setting_label(name: &str, origin: &str) -> String {
    if origin == FROM_ENVIRONMENT {
        format!("{PREFIX}{}", name.to_ascii_uppercase())
    } else {
        name.to_owned()
    }
}

impl Config {
    /// Where the master key is, or will be generated.
    pub fn key_file(&self) -> PathBuf {
        self.master_key_file
            .clone()
            .unwrap_or_else(|| self.data_dir.join(MASTER_KEY))
    }

    /// Reads the process environment, and the file named by `file` or by
    /// `TOKENVEIL_CONFIG`.
    pub fn load(file: Option<&Path>) -> Result<Self, ConfigError> {
        let environment = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect();
        Self::from_environment(environment, file)
    }

    fn from_environment(
        mut environment: BTreeMap<String, String>,
        file: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let from_variable = environment.remove(CONFIG_VARIABLE).map(PathBuf::from);
        let mut values = match file.map(Path::to_owned).or(from_variable) {
            Some(path) => read_file(&path)?,
            None => BTreeMap::new(),
        };
        values.extend(read_environment(&environment)?);
        let config = Self::from_sources(&Sources { values })?;
        for (first, second, incomplete) in [
            (
                "TOKENVEIL_TLS_CERT_FILE",
                "TOKENVEIL_TLS_KEY_FILE",
                config.tls_cert_file.is_some() != config.tls_key_file.is_some(),
            ),
            (
                "TOKENVEIL_ADMIN_USERNAME",
                "TOKENVEIL_ADMIN_PASSWORD",
                config.admin_username.is_some() != config.admin_password.is_some(),
            ),
        ] {
            if incomplete {
                return Err(ConfigError::Incomplete { first, second });
            }
        }
        Ok(config)
    }

    /// What the administration pages show as locked.
    /// How many large analyses run at the same time.
    pub fn admission(&self) -> AdmissionLimits {
        let machine = AdmissionLimits::for_this_machine();
        let permits = self.heavy_analyses.unwrap_or(machine.permits).max(1);
        AdmissionLimits {
            heavy_bytes: self.heavy_analysis_bytes.unwrap_or(machine.heavy_bytes),
            permits,
            queue: permits * 8,
            ..machine
        }
    }

    pub fn imposed(&self) -> ImposedSettings {
        let first_admin = self.admin_username.clone().zip(self.admin_password.clone());
        ImposedSettings {
            public_url: self.public_url.clone(),
            trusted_proxies: self.trusted_proxies.clone(),
            first_admin: first_admin.map(|(username, password)| FirstAdmin { username, password }),
            company_connection: self.company_connection.clone(),
            personal_accounts: self.personal_accounts.clone().map(|accounts| accounts.0),
            ldap: self.ldap.clone(),
            oidc: self.oidc.clone(),
        }
    }
}

fn read_environment(
    environment: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, (String, String)>, ConfigError> {
    let mut values = BTreeMap::new();
    for setting in SETTINGS {
        let plain = setting.variable();
        let in_file = format!("{plain}_FILE");
        let value = environment.get(&plain);
        let path = environment.get(&in_file).filter(|_| setting.secret);
        let text = match (value, path) {
            (Some(_), Some(_)) => {
                return Err(ConfigError::Twice {
                    plain,
                    file: in_file,
                })
            }
            (Some(text), None) => text.trim().to_owned(),
            (None, Some(path)) => std::fs::read_to_string(path)
                .map_err(|reason| ConfigError::Unreadable {
                    setting: in_file,
                    path: path.into(),
                    reason,
                })?
                .trim()
                .to_owned(),
            (None, None) => continue,
        };
        values.insert(setting.name.to_owned(), (text, FROM_ENVIRONMENT.to_owned()));
    }
    refuse_unknown_variables(environment)?;
    Ok(values)
}

/// A misspelt variable must not be ignored: the administrator would believe,
/// for example, that the key is kept outside the volume when it is not.
fn refuse_unknown_variables(environment: &BTreeMap<String, String>) -> Result<(), ConfigError> {
    let known: BTreeSet<String> = SETTINGS
        .iter()
        .flat_map(|s| {
            let plain = s.variable();
            let in_file = s.secret.then(|| format!("{plain}_FILE"));
            std::iter::once(plain).chain(in_file)
        })
        .collect();
    for name in environment.keys().filter(|n| n.starts_with(PREFIX)) {
        // Kubernetes adds these to every pod when a service is called "tokenveil".
        let injected = name.starts_with("TOKENVEIL_PORT") || name.starts_with("TOKENVEIL_SERVICE_");
        if !known.contains(name) && !injected {
            return Err(ConfigError::Unknown {
                name: name.clone(),
                origin: FROM_ENVIRONMENT.to_owned(),
                suggestion: closest(name, known.iter().map(String::as_str)),
            });
        }
    }
    Ok(())
}

fn read_file(path: &Path) -> Result<BTreeMap<String, (String, String)>, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|reason| ConfigError::Unreadable {
        setting: "configuration file".to_owned(),
        path: path.to_owned(),
        reason,
    })?;
    // The parser quotes the faulty line, which may hold a password: keep only
    // its number.
    let table: toml::Table = text.parse().map_err(|error: toml::de::Error| {
        let offset = error.span().map_or(0, |span| span.start);
        let line = text.as_bytes()[..offset.min(text.len())]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1;
        ConfigError::Syntax {
            path: path.to_owned(),
            line,
        }
    })?;
    let origin = path.display().to_string();
    let mut values = BTreeMap::new();
    for (name, value) in table {
        let Some(setting) = SETTINGS.iter().find(|s| s.name == name) else {
            return Err(ConfigError::Unknown {
                suggestion: closest(&name, SETTINGS.iter().map(|s| s.name)),
                name,
                origin,
            });
        };
        let text = match value {
            toml::Value::String(text) => text.trim().to_owned(),
            toml::Value::Integer(number) => number.to_string(),
            toml::Value::Boolean(flag) => flag.to_string(),
            _ => {
                return Err(ConfigError::Invalid {
                    setting: name,
                    origin,
                    expected: setting.expected,
                })
            }
        };
        values.insert(name, (text, origin.clone()));
    }
    Ok(values)
}

fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<String> {
    candidates
        .map(|candidate| (distance(name, candidate), candidate))
        .min()
        .filter(|(distance, _)| *distance <= 3)
        .map(|(_, candidate)| candidate.to_owned())
}

/// Number of characters to insert, remove or replace to go from `a` to `b`.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.bytes().enumerate() {
            let replaced = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn file(content: &str) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), content).unwrap();
        file
    }

    #[test]
    fn nothing_is_mandatory() {
        let config = Config::from_environment(BTreeMap::new(), None).unwrap();
        assert_eq!(config.listen, "127.0.0.1:8500".parse().unwrap());
        assert_eq!(config.master_key_file, None);
    }

    #[test]
    fn environment_wins_over_file() {
        let file = file("listen = \"127.0.0.1:1\"\nlog_level = \"debug\"");
        let config = Config::from_environment(
            env(&[("TOKENVEIL_LISTEN", "127.0.0.1:2")]),
            Some(file.path()),
        )
        .unwrap();
        assert_eq!(config.listen.port(), 2);
        assert_eq!(config.log_level, LogLevel::Debug);
    }

    #[test]
    fn errors_name_the_setting_and_the_fix() {
        let message = |pairs| {
            Config::from_environment(env(pairs), None)
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            message(&[("TOKENVEIL_LISTEN", "8500")]),
            "TOKENVEIL_LISTEN (environment) is not valid: \
             expected an address and a port, such as 0.0.0.0:8500"
        );
        assert_eq!(
            message(&[("TOKENVEIL_MASTER_KEYFILE", "/run/secrets/key")]),
            "TOKENVEIL_MASTER_KEYFILE (environment) is not a setting of this version, \
             did you mean TOKENVEIL_MASTER_KEY_FILE?"
        );
        assert!(message(&[("TOKENVEIL_TLS_CERT_FILE", "/c.pem")])
            .contains("TOKENVEIL_TLS_KEY_FILE go together"));
    }

    #[test]
    fn personal_accounts_are_locked_off_or_listed() {
        let imposed = |text| {
            Config::from_environment(env(&[("TOKENVEIL_PERSONAL_ACCOUNTS", text)]), None)
                .map(|config| config.imposed().personal_accounts)
        };
        assert_eq!(imposed("none").unwrap(), Some(vec![]));
        assert_eq!(
            imposed("claude, openai").unwrap(),
            Some(vec!["claude".to_owned(), "openai".to_owned()])
        );
        assert_eq!(imposed("").unwrap(), None);
        // An employee could otherwise point the server at any internal address.
        assert!(imposed("local").is_err());
        assert!(imposed("chatgpt").is_err());
    }

    #[test]
    fn only_the_configuration_allows_files_without_isolation() {
        let read = |text| {
            let name = "TOKENVEIL_ALLOW_UNISOLATED_FILES";
            Config::from_environment(env(&[(name, text)]), None).map(|c| c.allow_unisolated_files)
        };
        let usual = Config::from_environment(BTreeMap::new(), None).unwrap();
        assert!(!usual.allow_unisolated_files);
        assert!(read("true").unwrap() && !read("false").unwrap());
        assert!(read("yes").is_err());
    }

    #[test]
    fn a_directory_is_read_whole_or_refused() {
        let imposed = |text| {
            Config::from_environment(env(&[("TOKENVEIL_LDAP", text)]), None)
                .map(|config| config.imposed().ldap)
        };
        let ldap = imposed(r#"{"server": "dc.example.lan", "require_group_dn": "cn=ai"}"#)
            .unwrap()
            .unwrap();
        assert_eq!(ldap.require_group_dn, "cn=ai");
        let error = imposed(r#"{"server": "dc.example.lan", "require_group": "cn=ai"}"#);
        let error = error.unwrap_err().to_string();
        assert!(error.contains("docs/install/ldap.md"), "{error}");
    }

    #[test]
    fn unknown_key_in_file_is_refused() {
        let file = file("lisen = \"127.0.0.1:1\"");
        let error = Config::from_environment(BTreeMap::new(), Some(file.path())).unwrap_err();
        assert!(
            error.to_string().ends_with("did you mean listen?"),
            "{error}"
        );
    }

    #[test]
    fn syntax_error_gives_the_line_without_its_content() {
        let file = file("log_level = \"info\"\nlisten = fictitious-password\n");
        let error = Config::from_environment(BTreeMap::new(), Some(file.path())).unwrap_err();
        assert!(error.to_string().ends_with("line 2"), "{error}");
        assert!(!format!("{error:?}").contains("fictitious"));
    }

    #[test]
    fn kubernetes_service_variables_are_accepted() {
        let injected = env(&[
            ("TOKENVEIL_PORT", "tcp://10.0.0.1:80"),
            ("TOKENVEIL_PORT_80_TCP_ADDR", "10.0.0.1"),
            ("TOKENVEIL_SERVICE_HOST", "10.0.0.1"),
        ]);
        Config::from_environment(injected, None).unwrap();
    }

    fn reference() -> String {
        let mut text = String::from(
            "# Configuration\n\n\
             <!-- Generated from crates/tokenveil/src/config.rs by: \
             UPDATE_DOCS=1 cargo test -p tokenveil reference -->\n\n\
             Nothing here is required: the setup wizard and the administration pages are \
             enough. These settings exist for automated deployments.\n\n\
             Each setting is read from its environment variable, or from a TOML file under its \
             name in lowercase without the prefix: `TOKENVEIL_LOG_FORMAT=json` is the same as \
             `log_format = \"json\"`. The file is given by `--config` or `TOKENVEIL_CONFIG`. \
             The environment wins over the file, and both win over the administration pages, \
             which then show the field as locked.\n\n\
             A secret can also be read from a file, named by the same variable followed by \
             `_FILE`. An unknown name stops the start: a misspelt setting is never ignored.\n\n\
             | Variable | Default | Role |\n|---|---|---|\n",
        );
        for setting in SETTINGS {
            let default = match setting.default {
                "" => "not set".to_owned(),
                value => format!("`{value}`"),
            };
            let secret = if setting.secret { " Secret." } else { "" };
            text += &format!(
                "| `{}` | {default} | {}{secret} |\n",
                setting.variable(),
                setting.help.trim()
            );
        }
        text
    }

    #[test]
    fn reference_page_is_up_to_date() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/configuration.md");
        if std::env::var_os("UPDATE_DOCS").is_some() {
            std::fs::write(path, reference()).unwrap();
        }
        assert!(
            std::fs::read_to_string(path).unwrap_or_default() == reference(),
            "run: UPDATE_DOCS=1 cargo test -p tokenveil reference"
        );
    }
}
