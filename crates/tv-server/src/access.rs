//! Which AI account pays for a request: a company connection, or the user's
//! own account where an administrator allows it. The answer is computed again
//! for every request, and there is never a silent switch from one account to
//! another.

use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::state::ServerState;
use crate::store::{CompanyConnection, Result as DbResult, Role, Store, User, PERSONAL};

const POLICY: &str = "personal_accounts_policy";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Company,
    Personal,
}

/// Permission to use personal accounts of one provider. No rule means no.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalRule {
    pub provider: String,
    pub enabled: bool,
    /// Empty: everyone.
    #[serde(default)]
    pub groups: Vec<String>,
}

impl Store {
    /// `imposed` comes from the configuration of the server and wins.
    pub fn personal_rules(&self, imposed: Option<&[String]>) -> DbResult<Vec<PersonalRule>> {
        match imposed {
            Some(providers) => Ok(providers
                .iter()
                .map(|provider| PersonalRule {
                    provider: provider.clone(),
                    enabled: true,
                    groups: Vec::new(),
                })
                .collect()),
            None => Ok(self.setting(POLICY)?.unwrap_or_default()),
        }
    }

    pub fn save_personal_rules(&self, rules: &[PersonalRule]) -> DbResult<()> {
        self.save_setting(POLICY, &rules)
    }
}

/// Whether a list of groups includes the user. Entries are directory or SSO
/// groups, or `role:user` and `role:admin`. An empty list includes everyone.
fn includes(groups: &[String], user: &User) -> bool {
    let role = match user.role {
        Role::User => "role:user",
        Role::Admin => "role:admin",
    };
    groups.is_empty()
        || groups.iter().any(|group| {
            group.eq_ignore_ascii_case(role)
                || user
                    .groups
                    .iter()
                    .any(|own| own.to_lowercase() == group.to_lowercase())
        })
}

/// What a user asks for. Everything is optional.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Wanted {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub source: Option<Source>,
    pub connection_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub enum Chosen {
    Company(CompanyConnection),
    /// The user's own account at this provider.
    Personal(String),
}

/// The accounts within reach of one user, as of now.
pub struct Accounts {
    user: User,
    connections: Vec<CompanyConnection>,
    rules: Vec<PersonalRule>,
    /// Providers for which the user stored an account.
    stored: Vec<String>,
}

impl Accounts {
    pub fn load(store: &Store, user: &User, imposed: Option<&[String]>) -> DbResult<Self> {
        Ok(Self {
            user: user.clone(),
            connections: store.connections()?,
            rules: store.personal_rules(imposed)?,
            stored: store.personal_accounts(&user.username)?,
        })
    }

    /// Company connections this user may use, the default one first.
    pub fn company(&self) -> impl Iterator<Item = &CompanyConnection> {
        self.connections
            .iter()
            .filter(|connection| includes(&connection.groups, &self.user))
    }

    /// Whether the company has such a connection, for this user or not.
    pub fn exists(&self, matching: impl Fn(&CompanyConnection) -> bool) -> bool {
        self.connections.iter().any(matching)
    }

    pub fn personal_allowed(&self, provider: &str) -> bool {
        self.rules.iter().any(|rule| {
            rule.enabled && rule.provider == provider && includes(&rule.groups, &self.user)
        })
    }

    /// Providers whose personal account is stored and allowed.
    pub fn personal(&self) -> impl Iterator<Item = &str> {
        self.stored
            .iter()
            .map(String::as_str)
            .filter(|provider| self.personal_allowed(provider))
    }

    /// Providers whose personal account is stored and forbidden.
    pub fn dormant(&self) -> impl Iterator<Item = &str> {
        self.stored
            .iter()
            .map(String::as_str)
            .filter(|provider| !self.personal_allowed(provider))
    }

    /// `last` is the account that wrote the last reply of the conversation:
    /// provider and connection.
    pub fn choose(&self, wanted: &Wanted, last: Option<(&str, i64)>) -> ApiResult<Chosen> {
        let provider = wanted.provider.as_deref();
        let same_provider = |candidate: &str| provider.is_none_or(|p| p == candidate);
        if let Some(id) = wanted.connection_id {
            return self.company_connection(id);
        }
        match wanted.source {
            Some(Source::Company) => {
                // Goes on with the same connection when it still fits.
                let fits = |c: &&CompanyConnection| {
                    same_provider(&c.provider)
                        && wanted.model.as_deref().is_none_or(|m| model_allowed(c, m))
                };
                let same = last.and_then(|(_, id)| self.company().find(|c| c.id == id));
                let chosen = same
                    .filter(fits)
                    .or_else(|| self.company().find(fits))
                    .or_else(|| self.company().find(|c| same_provider(&c.provider)));
                match chosen {
                    Some(mine) => Ok(Chosen::Company(mine.clone())),
                    None if self.exists(|c| same_provider(&c.provider)) => Err(not_allowed()),
                    None => Err(no_account()),
                }
            }
            Some(Source::Personal) => {
                let own = match provider {
                    Some(provider) => provider,
                    None => self.personal().next().ok_or_else(no_account)?,
                };
                self.personal_account(own)
            }
            None => {
                // Goes on with the same account, or says why it cannot.
                if let Some((provider, id)) = last.filter(|(p, _)| same_provider(p)) {
                    return if id == PERSONAL {
                        self.personal_account(provider)
                    } else {
                        self.company_connection(id)
                    };
                }
                if let Some(mine) = self.company().find(|c| same_provider(&c.provider)) {
                    return Ok(Chosen::Company(mine.clone()));
                }
                let own = self.personal().find(|own| same_provider(own));
                own.map(|own| Chosen::Personal(own.to_owned()))
                    .ok_or_else(no_account)
            }
        }
    }

    fn company_connection(&self, id: i64) -> ApiResult<Chosen> {
        if let Some(mine) = self.company().find(|c| c.id == id) {
            return Ok(Chosen::Company(mine.clone()));
        }
        Err(if self.connections.iter().any(|c| c.id == id) {
            not_allowed()
        } else {
            ApiError::conflict(
                "account_gone",
                "The AI account used so far was removed. Choose another one.",
            )
        })
    }

    fn personal_account(&self, provider: &str) -> ApiResult<Chosen> {
        if !self.personal_allowed(provider) {
            return Err(personal_off());
        }
        if !self.stored.iter().any(|own| own == provider) {
            return Err(no_account());
        }
        Ok(Chosen::Personal(provider.to_owned()))
    }
}

/// Whether a connection lets its users call this model.
pub fn model_allowed(connection: &CompanyConnection, model: &str) -> bool {
    connection.allowed_models.is_empty() || connection.allowed_models.iter().any(|m| m == model)
}

fn not_allowed() -> ApiError {
    ApiError::forbidden(
        "connection_not_allowed",
        "Your account may not use this company connection.",
    )
}

pub fn personal_off() -> ApiError {
    ApiError::forbidden(
        "personal_accounts_off",
        "Your administrator has turned off personal accounts for this provider.",
    )
}

fn no_account() -> ApiError {
    ApiError::conflict(
        "no_ai_account",
        "No AI account is available for this provider. Ask your administrator.",
    )
}

impl ServerState {
    pub(crate) async fn accounts(&self, user: &User) -> ApiResult<Accounts> {
        let (user, imposed) = (user.clone(), self.imposed_personal().map(<[_]>::to_vec));
        self.run(move |store| Accounts::load(store, &user, imposed.as_deref()))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ContractState, Source as UserSource};

    fn connection(id: i64, provider: &str, groups: &[&str]) -> CompanyConnection {
        CompanyConnection {
            id,
            provider: provider.into(),
            name: format!("c{id}"),
            hint: String::new(),
            allowed_models: Vec::new(),
            groups: groups.iter().map(|g| (*g).into()).collect(),
            is_default: id == 1,
            created_at: 0.0,
            updated_at: 0.0,
            managed: false,
            state: ContractState::Ok,
            detail: String::new(),
            checked_at: None,
        }
    }

    fn accounts(connections: Vec<CompanyConnection>, rules: Vec<PersonalRule>) -> Accounts {
        Accounts {
            user: User {
                username: "alice".into(),
                source: UserSource::Ldap,
                role: Role::User,
                groups: vec!["cn=Dev,dc=example".into()],
                tenant: None,
                created_at: 0.0,
                last_login_at: None,
                confirmed_at: None,
                closed: None,
                new_identifier: None,
            },
            connections,
            rules,
            stored: vec!["claude".into(), "openai".into()],
        }
    }

    fn rule(provider: &str, enabled: bool, groups: &[&str]) -> PersonalRule {
        PersonalRule {
            provider: provider.into(),
            enabled,
            groups: groups.iter().map(|g| (*g).into()).collect(),
        }
    }

    fn pick(accounts: &Accounts, wanted: &Wanted, last: Option<(&str, i64)>) -> String {
        match accounts.choose(wanted, last) {
            Ok(Chosen::Company(c)) => c.name,
            Ok(Chosen::Personal(p)) => format!("own {p}"),
            Err(error) => error.code().to_owned(),
        }
    }

    fn provider(name: &str) -> Wanted {
        Wanted {
            provider: Some(name.into()),
            ..Wanted::default()
        }
    }

    #[test]
    fn personal_accounts_follow_the_policy() {
        let own = Wanted {
            source: Some(Source::Personal),
            ..provider("claude")
        };
        for (rules, expected) in [
            (vec![], "personal_accounts_off"),
            (vec![rule("claude", false, &[])], "personal_accounts_off"),
            (vec![rule("openai", true, &[])], "personal_accounts_off"),
            (
                vec![rule("claude", true, &["cn=hr,dc=example"])],
                "personal_accounts_off",
            ),
            (
                vec![rule("claude", true, &["CN=dev,DC=example"])],
                "own claude",
            ),
            (vec![rule("claude", true, &["role:user"])], "own claude"),
            (
                vec![rule("claude", true, &["role:admin"])],
                "personal_accounts_off",
            ),
            (vec![rule("claude", true, &[])], "own claude"),
        ] {
            let accounts = accounts(vec![connection(1, "claude", &[])], rules.clone());
            assert_eq!(pick(&accounts, &own, None), expected, "{rules:?}");
            assert_eq!(pick(&accounts, &provider("claude"), None), "c1");
        }
        let accounts = accounts(vec![], vec![rule("gemini", true, &[])]);
        let gemini = Wanted {
            source: Some(Source::Personal),
            ..provider("gemini")
        };
        assert_eq!(
            pick(&accounts, &gemini, None),
            "no_ai_account",
            "not stored"
        );
    }

    #[test]
    fn a_conversation_never_changes_account_by_itself() {
        let anything = Wanted::default();
        let on = || vec![rule("claude", true, &[])];
        let both = accounts(vec![connection(1, "claude", &[])], on());
        assert_eq!(
            pick(&both, &anything, Some(("claude", PERSONAL))),
            "own claude"
        );
        assert_eq!(pick(&both, &anything, Some(("claude", 1))), "c1");
        // Turned off, or withdrawn, in the middle of a conversation.
        let off = accounts(vec![connection(1, "claude", &[])], vec![]);
        assert_eq!(
            pick(&off, &anything, Some(("claude", PERSONAL))),
            "personal_accounts_off"
        );
        let closed = accounts(vec![connection(1, "claude", &["hr"])], on());
        assert_eq!(
            pick(&closed, &anything, Some(("claude", 1))),
            "connection_not_allowed"
        );
        let gone = accounts(vec![], on());
        assert_eq!(pick(&gone, &anything, Some(("claude", 1))), "account_gone");
        // Another provider is an explicit choice.
        assert_eq!(pick(&both, &provider("claude"), Some(("openai", 7))), "c1");
    }

    #[test]
    fn connections_are_limited_to_their_groups() {
        let accounts = accounts(
            vec![
                connection(1, "openai", &["hr"]),
                connection(2, "openai", &["cn=dev,dc=example"]),
            ],
            vec![],
        );
        assert_eq!(pick(&accounts, &provider("openai"), None), "c2");
        let first = Wanted {
            connection_id: Some(1),
            ..Wanted::default()
        };
        assert_eq!(pick(&accounts, &first, None), "connection_not_allowed");
        assert_eq!(accounts.company().count(), 1);
        assert_eq!(pick(&accounts, &provider("gemini"), None), "no_ai_account");
    }
}
