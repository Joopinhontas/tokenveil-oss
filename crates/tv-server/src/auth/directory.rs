//! Sign-in with an LDAP directory or Active Directory.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use ldap3::adapters::{Adapter, EntriesOnly, PagedResults};
use ldap3::{
    dn_escape, ldap_escape, Ldap, LdapConnAsync, LdapConnSettings, LdapError, LdapResult, Scope,
    SearchEntry, SearchOptions,
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{ApiError, ApiResult};
use crate::protected::directory::{Choice, PERSON};
use crate::settings::{stored_secret, Secret};
use crate::state::ServerState;
use crate::store::{now, Closed, ExternalLogin, Result as DbResult, Source, Store, Tenant, User};

const SETTINGS: &str = "ldap";
const BACKEND: &str = "auth_backend";
const DEFAULT_FILTER: &str = "(uid={username})";
const USERNAME: &str = "{username}";
const MEMBER_ATTRIBUTES: [&str; 3] = ["member", "uniqueMember", "memberUid"];

const CONNECT: Duration = Duration::from_secs(5);
const OPERATION: Duration = Duration::from_secs(5);
/// A whole sign-in, several servers of a slow directory included.
const WHOLE: Duration = Duration::from_secs(20);

/// Reading everybody.
const WHOLE_DIRECTORY: Duration = Duration::from_secs(120);
const PAGE: i32 = 500;
const MAX_ENTRIES: usize = 50_000;
/// The groups of the usual directories.
const GROUPS: &str = "(|(objectClass=group)(objectClass=groupOfNames)\
     (objectClass=groupOfUniqueNames)(objectClass=posixGroup))";

const INVALID_CREDENTIALS: u32 = 49;
const NO_SUCH_OBJECT: u32 = 32;
const REFERRAL: u32 = 10;

/// Connection to a directory. Empty texts mean that the field is not used.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LdapSettings {
    /// `ldaps://dc.example.com`, or `ldap://dc.example.com` which is then
    /// upgraded with StartTLS.
    pub server: String,
    pub base_dn: String,
    /// `{username}` stands for the name typed by the user.
    pub search_filter: String,
    /// Account that searches for the users. Empty: anonymous search.
    pub bind_dn: String,
    #[serde(with = "stored_secret")]
    pub bind_password: Option<Secret>,
    /// Same as a server written `ldaps://`.
    pub use_ssl: bool,
    /// Replaces the search when every user has the same form of name.
    pub user_dn_template: String,
    /// Only the members of this group may sign in.
    pub require_group_dn: String,
    /// Accepts `ldap://` without encryption: passwords are then readable on the
    /// network.
    pub allow_plain: bool,
    /// How often the directory is asked whether its people are still there.
    pub check_minutes: u32,
    /// How long they keep their access when it does not answer.
    pub max_silence_hours: u32,
}

impl Default for LdapSettings {
    fn default() -> Self {
        Self {
            server: String::new(),
            base_dn: String::new(),
            search_filter: String::new(),
            bind_dn: String::new(),
            bind_password: None,
            use_ssl: false,
            user_dn_template: String::new(),
            require_group_dn: String::new(),
            allow_plain: false,
            check_minutes: 5,
            max_silence_hours: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Local,
    Ldap,
}

impl Store {
    pub fn ldap_settings(&self) -> DbResult<LdapSettings> {
        Ok(self.setting(SETTINGS)?.unwrap_or_default())
    }

    pub fn save_ldap_settings(&self, settings: &LdapSettings) -> DbResult<()> {
        self.save_setting(SETTINGS, settings)?;
        self.trust_directory(settings);
        Ok(())
    }

    pub fn auth_backend(&self) -> DbResult<Backend> {
        Ok(self.setting(BACKEND)?.unwrap_or(Backend::Local))
    }

    pub fn save_auth_backend(&self, backend: Backend) -> DbResult<()> {
        self.save_setting(BACKEND, &backend)
    }
}

/// Why a directory did not accept a user. A closed list: what a directory
/// writes can name an account, so its words only go to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DirectoryError {
    /// Unknown name, ambiguous name or wrong password.
    #[error("the directory refused this user")]
    Refused,
    #[error("this user is not in the required group")]
    NotInGroup,
    #[error("the server address is missing")]
    ServerMissing,
    #[error("the server address must look like ldaps://directory.example.com")]
    ServerInvalid,
    #[error("the password of the service account is missing")]
    PasswordMissing,
    #[error("the search base is missing")]
    BaseMissing,
    #[error("the search filter must be valid and contain {{username}}")]
    FilterInvalid,
    #[error("the directory refused the service account")]
    AccountRefused,
    #[error("the directory refused the search")]
    SearchRefused,
    #[error("the directory refused to encrypt the connection")]
    NotEncrypted,
    #[error("the certificate of the directory is not accepted")]
    Certificate,
    #[error("the directory took too long to answer")]
    Timeout,
    #[error("the directory cannot be reached")]
    Unreachable,
}

impl DirectoryError {
    /// Stable identifier, for translation by the front end.
    pub fn code(self) -> &'static str {
        match self {
            Self::Refused => "ldap_user_refused",
            Self::NotInGroup => "not_in_group",
            Self::ServerMissing => "ldap_server_missing",
            Self::ServerInvalid => "ldap_server_invalid",
            Self::PasswordMissing => "ldap_password_missing",
            Self::BaseMissing => "ldap_base_missing",
            Self::FilterInvalid => "ldap_filter_invalid",
            Self::AccountRefused => "ldap_account_refused",
            Self::SearchRefused => "ldap_search_refused",
            Self::NotEncrypted => "ldap_not_encrypted",
            Self::Certificate => "ldap_certificate",
            Self::Timeout => "ldap_timeout",
            Self::Unreachable => "ldap_unreachable",
        }
    }
}

impl From<LdapError> for DirectoryError {
    fn from(error: LdapError) -> Self {
        let code = match &error {
            LdapError::FilterParsing => return Self::FilterInvalid,
            LdapError::Timeout { .. } => return Self::Timeout,
            // Only the request to encrypt fails like this.
            LdapError::LdapResult { result } => {
                tracing::warn!(answer = describe(result), "the directory refused StartTLS");
                return Self::NotEncrypted;
            }
            LdapError::Rustls { .. } | LdapError::DNSName { .. } => Self::Certificate,
            LdapError::Io { source } if is_tls(source) => Self::Certificate,
            _ => Self::Unreachable,
        };
        tracing::warn!(%error, "the directory did not answer");
        code
    }
}

fn is_tls(error: &std::io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|cause| cause.is::<rustls::Error>())
}

/// What the directory says about a user whose password is right.
#[derive(Debug)]
pub struct Person {
    /// Names of the groups, as written in the directory.
    pub groups: Vec<String>,
    /// What the directory gives to this entry and to no other, ever: a name
    /// can go to somebody else. `None` when it does not say.
    pub id: Option<String>,
}

/// What the directory says when nobody signs in.
#[derive(Debug)]
pub enum Standing {
    Present(Person),
    Left(Closed),
    /// The name is there with another identifier, which is given: it belongs
    /// to somebody else now, or the directory was made again.
    Replaced(String),
    /// Several entries have the name, and nothing tells which one it is.
    Unclear,
}

/// What the directory said of the people it was asked about.
#[derive(Debug, Default)]
pub struct Known {
    pub people: Vec<(String, Standing)>,
    /// It showed nobody at all, neither them nor others: that is a wrong
    /// setting or a directory being restored, and no departure.
    pub empty: bool,
}

struct Found {
    dn: String,
    groups: BTreeSet<String>,
    disabled: bool,
    id: Option<String>,
}

/// What is read of a user: the groups, and the ways of the usual directories
/// to say that an account is closed.
const ABOUT: [&str; 11] = [
    "memberOf",
    // Never given twice: OpenLDAP and most others, then Active Directory.
    "entryUUID",
    "objectGUID",
    // Active Directory.
    "userAccountControl",
    "accountExpires",
    // 389 Directory Server and FreeIPA, then OpenDJ, then eDirectory.
    "nsAccountLock",
    "ds-pwp-account-disabled",
    "loginDisabled",
    // OpenLDAP, with its password policy or with Unix accounts.
    "pwdAccountLockedTime",
    "shadowExpire",
    "1.1",
];

/// The identifier of an entry, which outlives its name. Active Directory
/// gives bytes.
fn identifier(entry: &SearchEntry) -> Option<String> {
    ["entryUUID", "objectGUID"].into_iter().find_map(|wanted| {
        let named = |name: &String| name.eq_ignore_ascii_case(wanted);
        let text = entry.attrs.iter().find(|(name, _)| named(name));
        let bytes = entry.bin_attrs.iter().find(|(name, _)| named(name));
        let hex = |bytes: &Vec<u8>| bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let text = text.and_then(|(_, values)| values.first().cloned());
        text.or_else(|| bytes.and_then(|(_, values)| values.first().map(hex)))
            .filter(|id: &String| !id.is_empty())
    })
}

/// Whether an account was closed by somebody. One that is locked for a while
/// after wrong passwords is not: anybody could close it from outside.
fn is_disabled(entry: &SearchEntry, now: f64) -> bool {
    const DISABLED: i64 = 2;
    /// Between 1601 and 1970, in seconds.
    const WINDOWS_EPOCH: f64 = 11_644_473_600.0;
    let value = |wanted: &str| {
        let named = |(name, _): &(&String, &Vec<String>)| name.eq_ignore_ascii_case(wanted);
        let values = entry.attrs.iter().find(named)?.1;
        values.first().map(|value| value.trim())
    };
    let number = |wanted| value(wanted).and_then(|text| text.parse::<i64>().ok());
    let on = |wanted| value(wanted).is_some_and(|text| text.eq_ignore_ascii_case("true"));
    let expired = number("accountExpires").is_some_and(|at| {
        // Both mean never.
        !matches!(at, 0 | i64::MAX) && at as f64 / 1e7 - WINDOWS_EPOCH < now
    });
    number("userAccountControl").is_some_and(|flags| flags & DISABLED != 0)
        || expired
        || on("nsAccountLock")
        || on("ds-pwp-account-disabled")
        || on("loginDisabled")
        || value("pwdAccountLockedTime") == Some("000001010000Z")
        || number("shadowExpire").is_some_and(|day| day > 0 && day as f64 * 86_400.0 < now)
}

impl LdapSettings {
    /// Address to call, and whether to upgrade it with StartTLS.
    fn address(&self) -> Result<(String, bool), DirectoryError> {
        let server = self.server.trim();
        if server.is_empty() {
            return Err(DirectoryError::ServerMissing);
        }
        let with_scheme = if server.contains("://") {
            server.to_owned()
        } else {
            format!("ldap://{server}")
        };
        let invalid = DirectoryError::ServerInvalid;
        let Ok(url) = Url::parse(&with_scheme) else {
            return Err(invalid);
        };
        let Some(host) = url.host_str().filter(|host| !host.is_empty()) else {
            return Err(invalid);
        };
        let secure = match url.scheme() {
            "ldaps" => true,
            "ldap" => self.use_ssl,
            _ => return Err(invalid),
        };
        let scheme = if secure { "ldaps" } else { "ldap" };
        let port = url.port().map(|port| format!(":{port}"));
        let address = format!("{scheme}://{host}{}", port.unwrap_or_default());
        Ok((address, !secure && !self.allow_plain))
    }

    /// Opens an encrypted connection whose certificate was checked, unless the
    /// administrator accepted a plain one.
    async fn connect(&self) -> Result<Ldap, DirectoryError> {
        let (address, starttls) = self.address()?;
        let tls = crate::tls::client_config()
            .inspect_err(|error| tracing::error!(%error, "no TLS configuration"))
            .map_err(|_| DirectoryError::Certificate)?;
        let settings = LdapConnSettings::new()
            .set_conn_timeout(CONNECT)
            .set_config(Arc::new(tls))
            .set_starttls(starttls);
        let (connection, ldap) = LdapConnAsync::with_settings(settings, &address).await?;
        tokio::spawn(async move {
            if let Err(error) = connection.drive().await {
                tracing::debug!(%error, "directory connection closed");
            }
        });
        Ok(ldap)
    }

    async fn service(&self) -> Result<Ldap, DirectoryError> {
        let mut ldap = self.connect().await?;
        let password = self.bind_password.as_ref().map_or("", Secret::expose);
        if self.bind_dn.is_empty() {
            return Ok(ldap);
        }
        if password.is_empty() {
            return Err(DirectoryError::PasswordMissing);
        }
        let answer = bind(&mut ldap, &self.bind_dn, password).await?;
        if answer.rc != 0 {
            tracing::warn!(
                answer = describe(&answer),
                "the directory refused the service account"
            );
            return Err(DirectoryError::AccountRefused);
        }
        Ok(ldap)
    }

    /// Opens a connection and signs the service account in.
    pub async fn check(&self) -> Result<(), DirectoryError> {
        let check = async {
            if self.user_dn_template.is_empty() && self.base_dn.is_empty() {
                return Err(DirectoryError::BaseMissing);
            }
            if self.user_dn_template.is_empty() {
                self.filter("test")?;
            }
            let mut ldap = self.service().await?;
            if self.bind_dn.is_empty() {
                // An anonymous connection proves nothing until it asks something.
                search(&mut ldap, "", Scope::Base, "(objectClass=*)", &["1.1"]).await?;
            }
            close(ldap).await;
            Ok(())
        };
        within_time(check).await
    }

    /// Checks a password. `known_groups` are the groups that matter here: they
    /// are tested one by one, because not every directory lists the groups of
    /// a user.
    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
        known_groups: &[String],
    ) -> Result<Person, DirectoryError> {
        // Directories answer yes to an empty password: it means "anonymous".
        if password.is_empty() || username.is_empty() {
            return Err(DirectoryError::Refused);
        }
        within_time(self.sign_in(username, password, known_groups)).await
    }

    async fn sign_in(
        &self,
        username: &str,
        password: &str,
        known_groups: &[String],
    ) -> Result<Person, DirectoryError> {
        let (mut found, service) = if self.user_dn_template.is_empty() {
            let mut service = self.service().await?;
            let found = self.find(&mut service, username).await?;
            (found, Some(service))
        } else {
            let name = dn_escape(username);
            let dn = self.user_dn_template.replace(USERNAME, &name);
            let found = Found {
                dn,
                groups: BTreeSet::new(),
                disabled: false,
                id: None,
            };
            (found, None)
        };

        let mut own = self.connect().await?;
        let answer = bind(&mut own, &found.dn, password).await?;
        match answer.rc {
            0 => {}
            INVALID_CREDENTIALS | NO_SUCH_OBJECT => return Err(DirectoryError::Refused),
            // Locked or expired account, and everything else: not signed in.
            _ => {
                tracing::warn!(answer = describe(&answer), "the directory refused a user");
                return Err(DirectoryError::Refused);
            }
        }
        // The service account may read more than the user.
        let mut reader = match service {
            Some(service) => {
                close(own).await;
                service
            }
            None => {
                let entry =
                    search(&mut own, &found.dn, Scope::Base, "(objectClass=*)", &ABOUT).await?;
                for entry in entry {
                    found.disabled |= is_disabled(&entry, now());
                    found.id = found.id.or_else(|| identifier(&entry));
                    found.groups.extend(member_of(entry));
                }
                own
            }
        };
        // Not every directory refuses the password of a closed account.
        if found.disabled {
            return Err(DirectoryError::Refused);
        }
        let id = found.id.clone();
        let groups = self
            .groups(&mut reader, username, found, known_groups)
            .await?;
        close(reader).await;
        if !self.allows(&groups) {
            return Err(DirectoryError::NotInGroup);
        }
        Ok(Person {
            groups: groups.into_iter().collect(),
            id,
        })
    }

    /// Whether the directory can be asked about somebody who is not there:
    /// without a search, only a read account may see other people.
    pub fn can_look_up(&self) -> bool {
        self.user_dn_template.is_empty() || !self.bind_dn.is_empty()
    }

    /// Asks the directory about people who signed in before, with one
    /// connection. Each comes with the identifier that the directory gave
    /// them then, if it did. Stops at the first failure, which comes with
    /// what was learnt until then.
    pub async fn look_up(
        &self,
        people: Vec<(String, Option<String>)>,
        known_groups: &[String],
    ) -> (Known, Result<(), DirectoryError>) {
        let mut known = Known {
            people: Vec::with_capacity(people.len()),
            // Until it shows somebody.
            empty: true,
        };
        let asked = self.ask_about(people, known_groups, &mut known).await;
        (known, asked)
    }

    async fn ask_about(
        &self,
        people: Vec<(String, Option<String>)>,
        known_groups: &[String],
        known: &mut Known,
    ) -> Result<(), DirectoryError> {
        let mut reader = within_time(self.service()).await?;
        if people.is_empty() && self.bind_dn.is_empty() {
            // An anonymous connection proves nothing until it asks something.
            search(&mut reader, "", Scope::Base, "(objectClass=*)", &["1.1"]).await?;
        }
        for (username, id) in people {
            let asked = self.standing(&mut reader, &username, id.as_deref(), known_groups);
            let standing = within_time(asked).await?;
            known.empty &= matches!(standing, Standing::Left(Closed::Gone));
            known.people.push((username, standing));
        }
        if known.empty && !known.people.is_empty() {
            known.empty = !within_time(self.shows_somebody(&mut reader)).await?;
        }
        close(reader).await;
        Ok(())
    }

    /// Whether any name at all could sign in.
    async fn shows_somebody(&self, reader: &mut Ldap) -> Result<bool, DirectoryError> {
        let Ok((base, filter)) = self.whole() else {
            return Ok(true);
        };
        let answer = reader
            .with_timeout(OPERATION)
            .with_search_options(SearchOptions::new().sizelimit(1))
            .search(base, Scope::Subtree, &filter, vec!["1.1"])
            .await?;
        let (entries, result) = (answer.0, answer.1);
        Ok(match result.rc {
            0 | REFERRAL | NO_SUCH_OBJECT => entries
                .iter()
                .any(|entry| !entry.is_ref() && !entry.is_intermediate()),
            // There are more than asked for, or this directory does not list
            // its people: neither says that nobody is left.
            _ => true,
        })
    }

    async fn standing(
        &self,
        reader: &mut Ldap,
        username: &str,
        known_id: Option<&str>,
        known_groups: &[String],
    ) -> Result<Standing, DirectoryError> {
        let mut found = if self.user_dn_template.is_empty() {
            self.entries(reader, username).await?
        } else {
            let dn = self
                .user_dn_template
                .replace(USERNAME, &dn_escape(username));
            let entry = search(reader, &dn, Scope::Base, "(objectClass=*)", &ABOUT).await?;
            entry.into_iter().map(Found::from).collect()
        };
        // Among several, the one that has the identifier is the person.
        let known = |found: &Found| known_id.is_some() && found.id.as_deref() == known_id;
        let found = match found.iter().position(known) {
            Some(place) => found.swap_remove(place),
            None => {
                let Some(only) = found.pop() else {
                    return Ok(Standing::Left(Closed::Gone));
                };
                if !found.is_empty() {
                    return Ok(Standing::Unclear);
                }
                only
            }
        };
        if let (Some(known), Some(id)) = (known_id, &found.id) {
            if known != id {
                return Ok(Standing::Replaced(id.clone()));
            }
        }
        if found.disabled {
            return Ok(Standing::Left(Closed::Disabled));
        }
        let id = found.id.clone();
        let groups = self.groups(reader, username, found, known_groups).await?;
        if !self.allows(&groups) {
            return Ok(Standing::Left(Closed::NotInGroup));
        }
        Ok(Standing::Present(Person {
            groups: groups.into_iter().collect(),
            id,
        }))
    }

    fn allows(&self, groups: &BTreeSet<String>) -> bool {
        self.require_group_dn.is_empty() || contains(groups, &self.require_group_dn)
    }

    /// Whether the delays can be used, and leave time for a second try.
    pub fn has_valid_delays(&self) -> bool {
        (1..=1440).contains(&self.check_minutes)
            && (1..=168).contains(&self.max_silence_hours)
            && self.check_minutes * 2 <= self.max_silence_hours * 60
    }

    /// Seconds that an account stays open without news.
    pub fn silence(&self) -> f64 {
        f64::from(self.max_silence_hours.clamp(1, 168)) * 3600.0
    }

    /// Where everybody is, and the search for any name that could sign in.
    fn whole(&self) -> Result<(&str, String), DirectoryError> {
        // The template names one user: the others are beside them.
        let beside = self.user_dn_template.split_once(',');
        let base = match self.base_dn.as_str() {
            "" => beside.map_or("", |(_, base)| base),
            base => base,
        };
        if base.is_empty() {
            return Err(DirectoryError::BaseMissing);
        }
        let filter = match self.user_dn_template.as_str() {
            "" => self.filter_of("*")?,
            _ => "(objectClass=person)".to_owned(),
        };
        Ok((base, filter))
    }

    /// The entries of the people and of the groups that are asked for.
    pub async fn everybody(
        &self,
        choice: Choice,
    ) -> Result<(Vec<SearchEntry>, Vec<SearchEntry>), DirectoryError> {
        let mut reader = within_time(self.service()).await?;
        let (base, filter) = self.whole()?;
        let mut found = (Vec::new(), Vec::new());
        if choice.people {
            found.0 = search_all(&mut reader, base, &filter, PERSON.to_vec()).await?;
        }
        if choice.groups {
            found.1 = search_all(&mut reader, base, GROUPS, vec!["cn"]).await?;
        }
        close(reader).await;
        Ok(found)
    }

    /// The search for one user.
    fn filter(&self, username: &str) -> Result<String, DirectoryError> {
        self.filter_of(&ldap_escape(username))
    }

    fn filter_of(&self, written: &str) -> Result<String, DirectoryError> {
        let filter = match self.search_filter.trim() {
            "" => DEFAULT_FILTER,
            filter => filter,
        };
        if !filter.contains(USERNAME) {
            return Err(DirectoryError::FilterInvalid);
        }
        Ok(filter.replace(USERNAME, written))
    }

    /// The only entry that matches the name. Two entries are a refusal.
    async fn find(&self, ldap: &mut Ldap, username: &str) -> Result<Found, DirectoryError> {
        let mut entries = self.entries(ldap, username).await?;
        match (entries.pop(), entries.is_empty()) {
            (Some(entry), true) => Ok(entry),
            _ => Err(DirectoryError::Refused),
        }
    }

    async fn entries(&self, ldap: &mut Ldap, username: &str) -> Result<Vec<Found>, DirectoryError> {
        let filter = self.filter(username)?;
        let entries = search(ldap, &self.base_dn, Scope::Subtree, &filter, &ABOUT).await?;
        let named = entries.into_iter().filter(|entry| !entry.dn.is_empty());
        Ok(named.map(Found::from).collect())
    }

    async fn groups(
        &self,
        ldap: &mut Ldap,
        username: &str,
        found: Found,
        known_groups: &[String],
    ) -> Result<BTreeSet<String>, DirectoryError> {
        let Found { dn, mut groups, .. } = found;
        let dn = ldap_escape(dn);
        let member = format!(
            "(|(member={dn})(uniqueMember={dn})(memberUid={}))",
            ldap_escape(username)
        );
        if !self.base_dn.is_empty() {
            let listed = search(ldap, &self.base_dn, Scope::Subtree, &member, &["1.1"]).await?;
            groups.extend(listed.into_iter().map(|entry| entry.dn));
        }
        // Groups kept elsewhere than under the search base.
        for group in known_groups.iter().chain([&self.require_group_dn]) {
            if !group.contains('=') || contains(&groups, group) {
                continue;
            }
            let found = search(ldap, group, Scope::Base, &member, &["1.1"]).await?;
            if !found.is_empty() {
                groups.insert(group.clone());
            }
        }
        Ok(groups)
    }

    /// How many members a group has, `None` when it cannot be read.
    pub async fn count_members(&self, group_dn: &str) -> Option<usize> {
        let count = async {
            let mut ldap = self.service().await?;
            let found = search(
                &mut ldap,
                group_dn,
                Scope::Base,
                "(objectClass=*)",
                &MEMBER_ATTRIBUTES,
            )
            .await?;
            close(ldap).await;
            Ok(found.into_iter().next().map(|entry| {
                let members: BTreeSet<String> = entry
                    .attrs
                    .into_iter()
                    .filter(|(name, _)| {
                        MEMBER_ATTRIBUTES
                            .iter()
                            .any(|known| known.eq_ignore_ascii_case(name))
                    })
                    .flat_map(|(_, values)| values)
                    .collect();
                members.len()
            }))
        };
        within_time(count).await.ok().flatten()
    }
}

async fn within_time<T>(
    work: impl std::future::Future<Output = Result<T, DirectoryError>>,
) -> Result<T, DirectoryError> {
    tokio::time::timeout(WHOLE, work)
        .await
        .unwrap_or_else(|_| Err(DirectoryError::Timeout))
}

async fn bind(ldap: &mut Ldap, dn: &str, password: &str) -> Result<LdapResult, LdapError> {
    ldap.with_timeout(OPERATION).simple_bind(dn, password).await
}

async fn close(mut ldap: Ldap) {
    // Nothing is lost if the server already closed the connection.
    let _ = ldap.unbind().await;
}

/// Entries found. Referrals to other servers are ignored: they would receive
/// the credentials of the service account.
async fn search(
    ldap: &mut Ldap,
    base: &str,
    scope: Scope,
    filter: &str,
    attributes: &[&str],
) -> Result<Vec<SearchEntry>, DirectoryError> {
    let answer = ldap
        .with_timeout(OPERATION)
        .with_search_options(SearchOptions::new().sizelimit(1000))
        .search(base, scope, filter, attributes)
        .await?;
    let (entries, result) = (answer.0, answer.1);
    match result.rc {
        0 | REFERRAL | NO_SUCH_OBJECT => Ok(entries
            .into_iter()
            .filter(|entry| !entry.is_ref() && !entry.is_intermediate())
            .map(SearchEntry::construct)
            .collect()),
        _ => {
            tracing::warn!(answer = describe(&result), "the directory refused a search");
            Err(DirectoryError::SearchRefused)
        }
    }
}

/// Every entry that matches, page by page: a directory refuses to give more
/// than a thousand at once.
async fn search_all(
    ldap: &mut Ldap,
    base: &str,
    filter: &str,
    attributes: Vec<&str>,
) -> Result<Vec<SearchEntry>, DirectoryError> {
    let reading = async {
        let pages: Vec<Box<dyn Adapter<'_, _, _>>> = vec![
            Box::new(EntriesOnly::new()),
            Box::new(PagedResults::new(PAGE)),
        ];
        let mut stream = ldap
            .with_timeout(OPERATION)
            .streaming_search_with(pages, base, Scope::Subtree, filter, attributes)
            .await?;
        let mut entries = Vec::new();
        while let Some(entry) = stream.next().await? {
            if entries.len() < MAX_ENTRIES {
                entries.push(SearchEntry::construct(entry));
            }
        }
        let result = stream.finish().await;
        if matches!(result.rc, 0 | REFERRAL) {
            return Ok(entries);
        }
        tracing::warn!(answer = describe(&result), "the directory refused a search");
        Err(DirectoryError::SearchRefused)
    };
    let in_time = tokio::time::timeout(WHOLE_DIRECTORY, reading).await;
    in_time.unwrap_or(Err(DirectoryError::Timeout))
}

/// The diagnostic text of a directory can name an account: only the standard
/// meaning of the code is kept.
fn describe(answer: &LdapResult) -> String {
    let text = LdapResult {
        text: String::new(),
        matched: String::new(),
        ..answer.clone()
    };
    text.to_string()
        .split(", dn:")
        .next()
        .unwrap_or_default()
        .to_owned()
}

impl From<SearchEntry> for Found {
    fn from(entry: SearchEntry) -> Self {
        Self {
            dn: entry.dn.clone(),
            disabled: is_disabled(&entry, now()),
            id: identifier(&entry),
            groups: member_of(entry).collect(),
        }
    }
}

fn member_of(entry: SearchEntry) -> impl Iterator<Item = String> {
    entry
        .attrs
        .into_iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("memberOf"))
        .flat_map(|(_, values)| values)
}

/// Directories do not care about the case of a name, nor about the spaces
/// after its commas.
fn contains(groups: &BTreeSet<String>, wanted: &str) -> bool {
    groups.iter().any(|group| same_name(group, wanted))
}

pub fn same_name(one: &str, other: &str) -> bool {
    let simple = |name: &str| {
        name.split(',')
            .map(|part| part.trim().to_lowercase())
            .collect::<Vec<_>>()
    };
    simple(one) == simple(other)
}

impl ServerState {
    /// The directory in use, if any.
    pub(crate) async fn directory(&self) -> ApiResult<Option<LdapSettings>> {
        if let Some(imposed) = self.imposed_ldap() {
            return Ok(Some(imposed.clone()));
        }
        self.run(|store| {
            Ok(match store.auth_backend()? {
                Backend::Ldap => Some(store.ldap_settings()?),
                Backend::Local => None,
            })
        })
        .await
    }
}

/// What matters in this application among the groups of the directory.
#[derive(Default)]
pub struct Mapping {
    tenants: Vec<Tenant>,
    pub groups: Vec<String>,
}

impl Mapping {
    pub async fn read(state: &ServerState) -> ApiResult<Self> {
        let imposed = state.imposed_personal().map(<[_]>::to_vec);
        let (tenants, mut groups) = state
            .run(move |store| {
                let mut groups = Vec::new();
                for connection in store.connections()? {
                    groups.extend(connection.groups);
                }
                for rule in store.personal_rules(imposed.as_deref())? {
                    groups.extend(rule.groups);
                }
                Ok((store.tenants()?, groups))
            })
            .await?;
        groups.extend(tenants.iter().map(|tenant| tenant.group_dn.clone()));
        groups.sort();
        groups.dedup();
        Ok(Self { tenants, groups })
    }

    pub fn tenant(&self, groups: &[String]) -> Option<&str> {
        let member = |tenant: &&Tenant| groups.iter().any(|g| same_name(g, &tenant.group_dn));
        let tenant = self.tenants.iter().find(member);
        tenant.map(|tenant| tenant.name.as_str())
    }
}

/// Signs a directory user in, and keeps what the directory says of them.
pub async fn sign_in(
    state: &ServerState,
    directory: &LdapSettings,
    username: &str,
    password: &str,
) -> ApiResult<Option<User>> {
    if super::check_new_username(username).is_err() {
        return Ok(None);
    }
    let mapping = Mapping::read(state).await?;
    let person = match directory
        .authenticate(username, password, &mapping.groups)
        .await
    {
        Ok(person) => person,
        Err(DirectoryError::Refused) => return Ok(None),
        Err(DirectoryError::NotInGroup) => {
            state
                .close_account(username, Source::Ldap, Closed::NotInGroup)
                .await?;
            return Err(ApiError::forbidden(
                "not_in_group",
                "Your account is not allowed to use this application. Ask your administrator.",
            ));
        }
        Err(error) => {
            tracing::error!(%error, "sign-in with the directory failed");
            return Err(ApiError::unavailable(
                "directory_unavailable",
                "The company directory does not answer. Try again later.",
            ));
        }
    };
    let tenant = mapping.tenant(&person.groups).map(str::to_owned);
    let name = username.to_owned();
    let user = state
        .run(move |store| {
            store.record_external_login(&ExternalLogin {
                username: &name,
                source: Source::Ldap,
                role: None,
                groups: &person.groups,
                tenant: tenant.as_deref(),
                directory_id: person.id.as_deref(),
            })
        })
        .await?;
    if user.is_none() {
        // The name of somebody who left, given to another person: what the
        // first one had open ends. Nothing happens to a local account.
        state
            .close_account(username, Source::Ldap, Closed::Gone)
            .await?;
    }
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(server: &str, use_ssl: bool, allow_plain: bool) -> Option<(String, bool)> {
        let settings = LdapSettings {
            server: server.into(),
            use_ssl,
            allow_plain,
            ..LdapSettings::default()
        };
        settings.address().ok()
    }

    #[test]
    fn encryption_is_the_default() {
        let to = |address: &str, starttls| Some((address.to_owned(), starttls));
        assert_eq!(
            at("ldaps://d.example", false, false),
            to("ldaps://d.example", false)
        );
        assert_eq!(
            at("ldap://d.example:1389", false, false),
            to("ldap://d.example:1389", true)
        );
        assert_eq!(at("d.example", false, false), to("ldap://d.example", true));
        assert_eq!(
            at("ldap://d.example:636", true, false),
            to("ldaps://d.example:636", false)
        );
        assert_eq!(
            at("ldap://d.example", false, true),
            to("ldap://d.example", false)
        );
        for wrong in ["", "http://d.example", "ldapi://%2ftmp", "ldap://"] {
            assert_eq!(at(wrong, false, false), None, "{wrong}");
        }
    }

    #[test]
    fn every_directory_has_its_way_to_close_an_account() {
        let now = 1_800_000_000.0;
        let closed = |name: &str, value: &str| {
            let entry = SearchEntry {
                dn: "uid=x".into(),
                attrs: [(name.to_owned(), vec![value.to_owned()])].into(),
                bin_attrs: Default::default(),
            };
            is_disabled(&entry, now)
        };
        for (name, value) in [
            ("userAccountControl", "514"),
            ("useraccountcontrol", "66050"),
            // 2020, in tenths of microseconds since 1601.
            ("accountExpires", "132223104000000000"),
            ("nsAccountLock", "TRUE"),
            ("ds-pwp-account-disabled", "true"),
            ("loginDisabled", "TRUE"),
            ("pwdAccountLockedTime", "000001010000Z"),
            ("shadowExpire", "1"),
        ] {
            assert!(closed(name, value), "{name} {value}");
        }
        for (name, value) in [
            ("userAccountControl", "512"),
            // Locked for a while by wrong passwords: anybody can do that.
            ("userAccountControl", "528"),
            ("pwdAccountLockedTime", "20270101120000Z"),
            ("accountExpires", "0"),
            ("accountExpires", "9223372036854775807"),
            // 2099.
            ("accountExpires", "157168512000000000"),
            ("nsAccountLock", "FALSE"),
            ("shadowExpire", "-1"),
            ("shadowExpire", "99999"),
            ("uid", "true"),
        ] {
            assert!(!closed(name, value), "{name} {value}");
        }
    }

    #[test]
    fn an_entry_is_known_by_what_is_never_given_twice() {
        let entry = |text: &[(&str, &str)], bytes: &[(&str, &[u8])]| SearchEntry {
            dn: "uid=x".into(),
            attrs: text
                .iter()
                .map(|(name, value)| ((*name).to_owned(), vec![(*value).to_owned()]))
                .collect(),
            bin_attrs: bytes
                .iter()
                .map(|(name, value)| ((*name).to_owned(), vec![value.to_vec()]))
                .collect(),
        };
        let id = |text, bytes| identifier(&entry(text, bytes));
        assert_eq!(id(&[("entryuuid", "0b6f-5e62")], &[]).unwrap(), "0b6f-5e62");
        // Active Directory gives sixteen bytes, seldom a text.
        assert_eq!(
            id(&[], &[("objectGUID", &[0xff, 0x01, 0x7a])]).unwrap(),
            "ff017a"
        );
        assert_eq!(id(&[("objectGUID", "zz")], &[]).unwrap(), "zz");
        assert_eq!(id(&[("uid", "x"), ("entryUUID", "")], &[]), None);
    }

    #[test]
    fn group_names_are_compared_like_a_directory_does() {
        assert!(same_name("cn=Dev, dc=Example", "CN=dev,DC=example"));
        assert!(!same_name("cn=dev,dc=example", "cn=dev,dc=example,dc=org"));
    }
}
