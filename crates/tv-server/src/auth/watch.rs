//! Asks the directory again and again whether its people are still there.
//!
//! Who was disabled, deleted or taken out of the required group loses
//! everything at once. A directory that does not answer takes nothing from
//! anybody until the time that the administrator allows has passed: the
//! accounts then stop by themselves, see [`crate::store::Trust`].

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use super::directory::{DirectoryError, Known, Mapping, Standing};
use crate::error::ApiResult;
use crate::protected::directory::REFRESH;
use crate::settings::LdapSettings;
use crate::state::ServerState;
use crate::store::{now, Closed, Left, Result as DbResult, Seen, Source, Store};

const REPORT: &str = "directory_watch";
/// Without a directory, only a change of the settings matters.
const IDLE: Duration = Duration::from_secs(3600);
/// More people than this who disappear together, and more than half of those
/// asked about: the read account or the settings are the likely cause.
const FEW: usize = 3;
/// Absence after which the connectors of an SSO user are forgotten. Nobody
/// tells whether they left, and they must sign in there again afterwards.
const LONG_ABSENCE: f64 = 30.0 * 86_400.0;

#[derive(Default)]
pub struct Watch {
    settings_changed: Notify,
    /// Last time that the names were read, to be protected.
    names_read: Mutex<Option<Instant>>,
}

impl Watch {
    /// The next check takes place now.
    pub fn now(&self) {
        *self.names() = None;
        self.settings_changed.notify_one();
    }

    fn names(&self) -> MutexGuard<'_, Option<Instant>> {
        self.names_read
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the last checks gave, for the diagnosis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    /// Last time that the directory answered about everybody.
    pub answered_at: Option<f64>,
    /// Why the last check failed.
    pub failure: Option<String>,
    /// People who disappeared together, and were left alone.
    pub doubtful: usize,
    /// Names that several entries of the directory have.
    pub unclear: Vec<String>,
    /// Why the names to protect could not be read again.
    pub names_failure: Option<String>,
}

impl Store {
    pub fn watch_report(&self) -> DbResult<Report> {
        Ok(self.setting(REPORT)?.unwrap_or_default())
    }
}

/// What to do about the people that the directory was asked about.
#[derive(Default)]
struct Sorted {
    present: Vec<Seen>,
    left: Vec<(String, Closed)>,
    /// Names with another identifier than before, which is given.
    replaced: Vec<(String, String)>,
    /// How many more seem to have left, and are left alone.
    doubtful: usize,
    unclear: Vec<String>,
}

fn sort(known: Known, mapping: &Mapping) -> Sorted {
    let asked = known.people.len();
    let mut sorted = Sorted::default();
    for (username, standing) in known.people {
        match standing {
            Standing::Present(person) => sorted.present.push(Seen {
                tenant: mapping.tenant(&person.groups).map(str::to_owned),
                username,
                id: person.id,
                groups: person.groups,
            }),
            Standing::Left(why) => sorted.left.push((username, why)),
            Standing::Replaced(id) => {
                sorted.left.push((username.clone(), Closed::Gone));
                sorted.replaced.push((username, id));
            }
            Standing::Unclear => sorted.unclear.push(username),
        }
    }
    // An account marked as disabled was seen: there is no doubt about it.
    let missing = |(_, why): &(String, Closed)| *why != Closed::Disabled;
    let count = sorted.left.iter().filter(|left| missing(left)).count();
    let crowd = count > FEW && count * 2 > asked;
    if crowd || known.empty {
        sorted.left.retain(|left| !missing(left));
        sorted.doubtful = count;
    }
    sorted
}

impl ServerState {
    pub(crate) async fn watch_directory(&self) {
        loop {
            let pause = match self.directory().await {
                Ok(Some(directory)) => {
                    if let Err(error) = self.check_directory().await {
                        tracing::warn!(?error, "the accounts were not checked");
                    }
                    Duration::from_secs(60 * u64::from(directory.check_minutes.clamp(1, 1440)))
                }
                Ok(None) => IDLE,
                Err(error) => {
                    tracing::warn!(?error, "the settings of the directory were not read");
                    Duration::from_secs(60)
                }
            };
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                () = self.watch().settings_changed.notified() => {}
            }
        }
    }

    /// Asks the directory about everybody who still has access through it.
    pub async fn check_directory(&self) -> ApiResult<()> {
        let Some(directory) = self.directory().await? else {
            return Ok(());
        };
        let mut report = self.run(Store::watch_report).await?;
        let checked = self.check_people(&directory, &mut report).await?;
        report.failure = checked.err().map(|error| error.code().to_owned());
        let due = self
            .watch()
            .names()
            .is_none_or(|at| at.elapsed() >= REFRESH);
        if report.failure.is_none() && due && directory.can_look_up() {
            let choice = self.run(Store::directory_choice).await?;
            let read = self.refresh_directory_terms(&directory, choice).await?;
            if read.is_ok() {
                *self.watch().names() = Some(Instant::now());
            }
            report.names_failure = read.err().map(|error| error.code().to_owned());
        }
        self.run(move |store| store.save_setting(REPORT, &report))
            .await
    }

    async fn check_people(
        &self,
        directory: &LdapSettings,
        report: &mut Report,
    ) -> ApiResult<Result<(), DirectoryError>> {
        if !directory.can_look_up() {
            return Ok(directory.check().await);
        }
        let asked_at = now();
        let people = self.run(Store::held_by_directory).await?;
        let mapping = Mapping::read(self).await?;
        let (known, outcome) = directory.look_up(people, &mapping.groups).await;
        let mut sorted = sort(known, &mapping);
        if sorted.doubtful > 0 {
            tracing::error!(
                people = sorted.doubtful,
                "too many people disappeared from the directory together: nobody was closed"
            );
        }
        if !sorted.replaced.is_empty() && outcome.is_ok() {
            // Made again, maybe: the administrator is shown everybody at once.
            let others = self.run(Store::open_in_directory).await?;
            let (others, _) = directory.look_up(others, &mapping.groups).await;
            sorted.replaced.extend(sort(others, &mapping).replaced);
        }
        report.doubtful = sorted.doubtful;
        report.unclear = sorted.unclear;
        let Sorted {
            present,
            left,
            replaced,
            ..
        } = sorted;
        self.run(move |store| {
            store.confirm(&present, asked_at)?;
            store.note_new_identifiers(&replaced)
        })
        .await?;
        for (username, why) in left {
            self.close_at(username, Source::Ldap, why, asked_at).await?;
        }
        if outcome.is_ok() {
            report.answered_at = Some(asked_at);
        }
        Ok(outcome)
    }

    /// Closes an account that was just refused at the door.
    pub(crate) async fn close_account(
        &self,
        username: &str,
        source: Source,
        why: Closed,
    ) -> ApiResult<()> {
        self.close_at(username.to_owned(), source, why, now()).await
    }

    async fn close_at(
        &self,
        username: String,
        source: Source,
        why: Closed,
        asked_at: f64,
    ) -> ApiResult<()> {
        let left = self
            .run(move |store| store.close_account(&username, source, why, asked_at))
            .await?;
        self.see_off(left);
        Ok(())
    }

    /// What is left to do outside of the database.
    pub(crate) fn see_off(&self, left: impl IntoIterator<Item = Left>) {
        for left in left {
            tracing::info!("an account was closed: nobody vouches for it any more");
            self.forget_connectors(left);
        }
    }

    pub(crate) async fn forget_absent(&self) -> ApiResult<()> {
        let left = self
            .run(|store| store.forget_absent(now() - store.trust().sso_keys.max(LONG_ABSENCE)))
            .await?;
        for left in left {
            self.forget_connectors(left);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::directory::Person;
    use super::*;

    fn sorted(present: usize, gone: usize, disabled: usize) -> (usize, usize, usize) {
        let person = |_| {
            Standing::Present(Person {
                groups: Vec::new(),
                id: None,
            })
        };
        let known = (0..present).map(person);
        let known = known.chain((0..gone).map(|_| Standing::Left(Closed::Gone)));
        let known = known.chain((0..disabled).map(|_| Standing::Left(Closed::Disabled)));
        let known = Known {
            people: known
                .enumerate()
                .map(|(n, it)| (format!("user{n}"), it))
                .collect(),
            empty: false,
        };
        let sorted = sort(known, &Mapping::default());
        (sorted.present.len(), sorted.left.len(), sorted.doubtful)
    }

    #[test]
    fn a_crowd_that_disappears_is_a_mistake_and_not_a_departure() {
        assert_eq!(sorted(0, 1, 0), (0, 1, 0), "a small company");
        assert_eq!(sorted(1, 3, 0), (1, 3, 0));
        assert_eq!(sorted(1, 4, 0), (1, 0, 4));
        assert_eq!(sorted(40, 30, 0), (40, 30, 0), "less than half");
        // Those that the directory shows as disabled are sure.
        assert_eq!(sorted(0, 10, 20), (0, 30, 0));
        assert_eq!(sorted(0, 30, 20), (0, 20, 30));
    }
}
