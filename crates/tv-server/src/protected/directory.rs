//! Names, addresses and accounts of the employees, taken from the directory to
//! be protected. Off until an administrator asks for it.

use std::time::Duration;

use ldap3::SearchEntry;
use serde::{Deserialize, Serialize};

use super::{both_orders, safe_only, Lexicon};
use crate::auth::directory::DirectoryError;
use crate::error::{ApiError, ApiResult};
use crate::settings::LdapSettings;
use crate::state::ServerState;
use crate::store::{ListTerms, Result as DbResult, Store};

const SETTING: &str = "directory_terms";
/// People come and go slowly: no need to read them all every few minutes.
pub const REFRESH: Duration = Duration::from_secs(3600);

/// What the administrator takes from the directory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub people: bool,
    pub groups: bool,
}

impl Choice {
    pub fn is_off(self) -> bool {
        self == Self::default()
    }
}

impl Store {
    pub fn directory_choice(&self) -> DbResult<Choice> {
        Ok(self.setting(SETTING)?.unwrap_or_default())
    }
}

/// Attributes read for a person.
pub const PERSON: [&str; 8] = [
    "displayName",
    "cn",
    "givenName",
    "sn",
    "mail",
    "userPrincipalName",
    "uid",
    "sAMAccountName",
];

fn values<'a>(entry: &'a SearchEntry, wanted: &'a str) -> impl Iterator<Item = &'a str> {
    let named = move |(name, _): &(&String, &Vec<String>)| name.eq_ignore_ascii_case(wanted);
    let found = entry.attrs.iter().filter(named);
    found.flat_map(|(_, values)| values.iter().map(|value| value.trim()))
}

/// The terms that protect a person. Never the first name nor the family name
/// alone: "Pierre Martin" must not mask every "pierre".
fn person(entry: &SearchEntry) -> Vec<(&'static str, String)> {
    let mut terms = Vec::new();
    let accounts = ["uid", "sAMAccountName"];
    let accounts = accounts.iter().flat_map(|name| values(entry, name));
    for account in accounts {
        // Computers have accounts too.
        if account.ends_with('$') {
            return Vec::new();
        }
        terms.push(("SYSTEM_USER", account.to_owned()));
    }
    let addresses = ["mail", "userPrincipalName"];
    let addresses = addresses.iter().flat_map(|name| values(entry, name));
    let addresses = addresses.filter(|address| address.contains('@'));
    terms.extend(addresses.map(|address| ("EMAIL_ADDRESS", address.to_owned())));
    let mut names = Vec::new();
    for name in ["displayName", "cn"] {
        for name in values(entry, name) {
            match name.split_once(',') {
                // "Martin, Pierre" is how Active Directory likes it.
                Some((family, given)) => names.extend(both_orders(given.trim(), family.trim())),
                None => names.push(name.to_owned()),
            }
        }
    }
    let given = values(entry, "givenName").next();
    if let (Some(given), Some(family)) = (given, values(entry, "sn").next()) {
        names.extend(both_orders(given, family));
    }
    // One word is a first name, a family name or an account.
    names.retain(|name| name.split_whitespace().count() > 1);
    terms.extend(names.into_iter().map(|name| ("PERSON", name)));
    terms
}

impl LdapSettings {
    /// The terms that the directory gives now.
    async fn terms(&self, choice: Choice) -> Result<ListTerms, DirectoryError> {
        let (people, groups) = self.everybody(choice).await?;
        let built = tokio::task::spawn_blocking(move || {
            let mut terms: Vec<_> = people.iter().flat_map(person).collect();
            let names = groups.iter().flat_map(|group| values(group, "cn"));
            terms.extend(names.map(|name| ("GROUP", name.to_owned())));
            safe_only(&Lexicon::load(), terms)
        });
        built.await.map_err(|_| DirectoryError::Unreachable)
    }
}

impl ServerState {
    /// Reads the names again. Without an answer, the older ones stay.
    pub(crate) async fn refresh_directory_terms(
        &self,
        directory: &LdapSettings,
        choice: Choice,
    ) -> ApiResult<Result<(), DirectoryError>> {
        if choice.is_off() {
            return Ok(Ok(()));
        }
        let terms = match directory.terms(choice).await {
            Ok(terms) => terms,
            Err(error) => return Ok(Err(error)),
        };
        self.run(move |store| store.save_directory_terms(&terms))
            .await?;
        Ok(Ok(()))
    }

    /// Applies the choice of the administrator at once. Nothing changes when
    /// the directory does not answer.
    pub(crate) async fn choose_directory_terms(&self, choice: Choice) -> ApiResult<()> {
        if !choice.is_off() {
            let directory = self.directory().await?.ok_or_else(|| {
                ApiError::conflict("ldap_off", "Sign-in with the directory is off.")
            })?;
            if !directory.can_look_up() {
                return Err(ApiError::conflict(
                    "directory_no_reader",
                    "The directory has no read account: its names cannot be listed.",
                ));
            }
            let read = self.refresh_directory_terms(&directory, choice).await?;
            read.map_err(|error| ApiError::unavailable(error.code(), error.to_string()))?;
        }
        self.run(move |store| {
            store.save_setting(SETTING, &choice)?;
            if choice.is_off() {
                store.delete_directory_terms()?;
            }
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(attributes: &[(&str, &str)]) -> SearchEntry {
        let mut attrs = std::collections::HashMap::<String, Vec<String>>::new();
        for (name, value) in attributes {
            let values = attrs.entry((*name).to_owned()).or_default();
            values.push((*value).to_owned());
        }
        SearchEntry {
            dn: String::new(),
            attrs,
            bin_attrs: Default::default(),
        }
    }

    fn protected(attributes: &[(&str, &str)]) -> ListTerms {
        safe_only(&Lexicon::load(), person(&entry(attributes)))
    }

    #[test]
    fn a_person_is_protected_whole() {
        let terms = protected(&[
            ("displayname", "Martin, Pierre"),
            ("cn", "Pierre Martin"),
            ("givenName", "Pierre"),
            ("sn", "Martin"),
            ("mail", "pierre.martin@novalys.example"),
            ("userPrincipalName", "pmartin@novalys.example"),
            ("sAMAccountName", "pmartin"),
        ]);
        assert_eq!(terms["PERSON"], ["Martin Pierre", "Pierre Martin"]);
        assert_eq!(
            terms["EMAIL_ADDRESS"],
            ["pierre.martin@novalys.example", "pmartin@novalys.example"]
        );
        assert_eq!(terms["SYSTEM_USER"], ["pmartin"]);
    }

    #[test]
    fn a_first_name_or_a_machine_protects_nothing() {
        let terms = protected(&[("cn", "Pierre"), ("uid", "pierre"), ("sn", "Martin")]);
        assert!(terms.is_empty(), "{terms:?}");
        let machine = [("cn", "PC Front Desk"), ("sAMAccountName", "PC-0042$")];
        assert!(protected(&machine).is_empty());
    }
}
