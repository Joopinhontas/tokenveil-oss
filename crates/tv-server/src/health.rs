//! Diagnosis shared by the administration page and `tokenveil doctor`.

use std::time::SystemTime;

use serde::Serialize;
use tv_docs::Isolation;

use crate::state::ServerState;
use crate::store::{now, CompanyConnection, ContractState, DbError, Store};

const OLD_BACKUP_DAYS: u64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    Ok,
    Warning,
    Error,
}

/// Result of one check. `detail` is written for an administrator and never
/// contains a sensitive value.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub state: CheckState,
    /// Stable identifier of the situation, for translation by the front end.
    pub code: &'static str,
    /// What the situation is about: names of connections, a number of days.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<String>,
    pub detail: String,
}

impl Check {
    fn ok(id: &'static str, detail: impl Into<String>) -> Self {
        Self::new(id, CheckState::Ok, "ok", detail)
    }

    fn warning(id: &'static str, code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(id, CheckState::Warning, code, detail)
    }

    fn error(id: &'static str, code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(id, CheckState::Error, code, detail)
    }

    fn new(
        id: &'static str,
        state: CheckState,
        code: &'static str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id,
            state,
            code,
            about: Vec::new(),
            detail: detail.into(),
        }
    }

    fn about(self, about: Vec<String>) -> Self {
        Self { about, ..self }
    }
}

/// Why files are refused, and what to do about it.
pub(crate) const NOT_ISOLATED: &str = "Files are refused: this system does not isolate the \
     process that reads them, so a hostile file could reach the data of the server. Linux 5.13 or \
     later with Landlock and seccomp is needed. In a container, its security profile must allow \
     them. To read files anyway, at that risk: TOKENVEIL_ALLOW_UNISOLATED_FILES=true";

impl ServerState {
    /// Checks the whole instance.
    pub async fn health(&self) -> Vec<Check> {
        self.health_seen_over(None).await
    }

    /// `https` tells how the administrator reached the page, when known.
    pub(crate) async fn health_seen_over(&self, https: Option<bool>) -> Vec<Check> {
        let imposed = self.imposed_personal().map(<[_]>::to_vec);
        let stored = self
            .run(move |store| {
                Ok(vec![
                    database(store),
                    master_key(store),
                    backup(store),
                    setup(store),
                    provider(store, imposed.as_deref())?,
                ])
            })
            .await
            .unwrap_or_else(|_| {
                vec![Check::error(
                    "database",
                    "database_unavailable",
                    "The database does not answer.",
                )]
            });
        let detection = match self.check_engine().await {
            Ok(()) => Check::ok("detection", "Sensitive data is found in a test sample."),
            Err(error) => Check::error(
                "detection",
                "detection_failed",
                format!("{error}. Messages are blocked."),
            ),
        };
        let mut checks = vec![detection];
        checks.extend(stored);
        checks.extend(self.file_reader_check().await);
        checks.extend(self.directory_check().await);
        checks.extend(self.accounts_check().await);
        checks.extend(self.sso_check().await);
        checks.push(self.transport(https));
        checks
    }

    /// What a hostile file could reach, on this very machine.
    async fn file_reader_check(&self) -> Option<Check> {
        let worker = self.reader()?.clone();
        let allowed = worker.unconfined;
        let id = "file_reader";
        let seen = tokio::task::spawn_blocking(move || worker.isolation()).await;
        Some(match seen {
            Ok(Ok(Isolation {
                files: true,
                network: true,
            })) => Check::ok(
                id,
                "Files are read apart, without access to the data nor to the network.",
            ),
            Ok(Ok(_)) if !allowed => Check::error(id, "reader_not_isolated", NOT_ISOLATED),
            Ok(Ok(Isolation { files, network })) => {
                let (code, reached) = match (files, network) {
                    (false, true) => ("reader_reaches_data", "the data of the server"),
                    (true, false) => ("reader_reaches_network", "the network"),
                    _ => (
                        "reader_reaches_all",
                        "the data of the server and the network",
                    ),
                };
                Check::warning(
                    id,
                    code,
                    format!(
                        "Files are read because TOKENVEIL_ALLOW_UNISOLATED_FILES allows it, but \
                         the process that reads them can still reach {reached}: a hostile file \
                         could use it. Linux 5.13 or later with Landlock \
                         and seccomp prevents this. In a container, its security profile must \
                         allow them."
                    ),
                )
            }
            _ => Check::error(
                id,
                "reader_broken",
                "The process that reads files does not start: files are refused.",
            ),
        })
    }

    /// The company directory, when it is used.
    async fn directory_check(&self) -> Option<Check> {
        let directory = self.directory().await.ok().flatten()?;
        Some(match directory.check().await {
            Ok(()) => Check::ok("directory", "The company directory answers."),
            Err(error) => Check::error(
                "directory",
                error.code(),
                format!(
                    "The company directory cannot be used: {error}. Local accounts still work."
                ),
            ),
        })
    }

    /// Whether people who leave the directory lose their access here.
    async fn accounts_check(&self) -> Option<Check> {
        let directory = self.directory().await.ok().flatten()?;
        let read = |store: &Store| Ok((store.watch_report()?, store.new_identifiers()?));
        let (report, renewed) = self.run(read).await.ok()?;
        let id = "directory_accounts";
        let limit = directory.max_silence_hours;
        if !directory.can_look_up() {
            return Some(
                Check::warning(
                    id,
                    "directory_no_reader",
                    format!(
                        "The directory is only asked when somebody signs in: an account closed \
                         there works here for up to {limit} hours more. Add a read account \
                         (bind DN) to close it within minutes."
                    ),
                )
                .about(vec![limit.to_string()]),
            );
        }
        if renewed > 0 {
            let detail = format!(
                "The directory gives a new identifier to {renewed} accounts. If it was made again, \
                 they are the same people: say so in Administration, Users. Otherwise somebody \
                 else has the name now, and cannot sign in until the older account is deleted."
            );
            let check = if report.doubtful > 0 {
                Check::error(id, "directory_renewed", detail)
            } else {
                Check::warning(id, "directory_renewed", detail)
            };
            return Some(check.about(vec![renewed.to_string(), limit.to_string()]));
        }
        if report.doubtful > 0 {
            return Some(
                Check::error(
                    id,
                    "directory_doubtful",
                    format!(
                        "{} people disappeared from the directory together. Nobody was closed: \
                         check the base, the filter, the group and the rights of the read \
                         account. Without a correction, they lose their access {limit} hours \
                         after the last good answer.",
                        report.doubtful
                    ),
                )
                .about(vec![report.doubtful.to_string(), limit.to_string()]),
            );
        }
        if !report.unclear.is_empty() {
            let names = report.unclear.join(", ");
            let detail = format!(
                "Several entries of the directory have the same user name: {names}. Nothing tells \
                 which one is the person: they cannot sign in, and lose their access {limit} \
                 hours after the last good answer. Correct the directory or the user filter."
            );
            return Some(
                Check::warning(id, "directory_twins", detail).about(vec![names, limit.to_string()]),
            );
        }
        let silent = now() - report.answered_at.unwrap_or_default();
        if report.failure.is_none() {
            return Some(Check::ok(
                id,
                format!(
                    "Accounts closed in the directory lose their access within {} minutes, or \
                     after {limit} hours when it does not answer.",
                    directory.check_minutes
                ),
            ));
        }
        Some(if silent > directory.silence() {
            Check::error(
                id,
                "directory_silent_closed",
                format!(
                    "The directory has not answered for more than {limit} hours: its users lost \
                     their access until it does."
                ),
            )
            .about(vec![limit.to_string()])
        } else {
            let left = ((directory.silence() - silent) / 60.0).ceil().to_string();
            let detail = format!(
                "The directory does not answer: nobody can be checked. Its users lose their \
                 access in {left} minutes if it stays silent."
            );
            Check::warning(id, "directory_silent", detail).about(vec![left])
        })
    }

    /// The single sign-on provider, when it is used.
    async fn sso_check(&self) -> Option<Check> {
        let oidc = self.oidc().await.ok().flatten()?;
        Some(match crate::auth::oidc::check(&oidc).await {
            Ok(_) => Check::ok(
                "sso",
                format!(
                    "The single sign-on provider answers. Without a new sign-in, sessions stop \
                     after {} hours and keys after {} days.",
                    oidc.session_hours, oidc.key_days
                ),
            ),
            Err(error) => Check::error(
                "sso",
                error.cause(),
                format!("Single sign-on cannot be used: {error}. Local accounts still work."),
            ),
        })
    }

    fn transport(&self, https: Option<bool>) -> Check {
        let declared = self.public_url().map(|url| url.scheme() == "https");
        let secure = self.serves_https() || https.or(declared).unwrap_or(false);
        if secure {
            Check::ok("https", "The application is reached over HTTPS.")
        } else if https.or(declared).is_none() {
            Check::warning(
                "https",
                "https_unknown",
                "The public address is not set, so HTTPS cannot be checked from here.",
            )
        } else {
            Check::warning(
                "https",
                "https_off",
                "The application is reached over plain HTTP: passwords and messages \
                 can be read on the network. Put it behind an HTTPS proxy or add a certificate. \
                 A proxy on another machine is believed once TOKENVEIL_TRUSTED_PROXIES names it.",
            )
        }
    }
}

fn database(store: &Store) -> Check {
    match store.check_integrity() {
        Ok(()) => Check::ok("database", "The database is readable and consistent."),
        Err(DbError::Damaged) => Check::error(
            "database",
            "database_damaged",
            "The database file is damaged. Restore a backup.",
        ),
        Err(error) => Check::error("database", "database_unavailable", error.to_string()),
    }
}

fn master_key(store: &Store) -> Check {
    if store.old_keys_can_be_removed() {
        Check::warning(
            "master_key",
            "old_key_left",
            "The key was replaced and the data uses the new one. \
             Remove the older lines from the key file.",
        )
    } else if store.key_is_beside_database() {
        Check::ok(
            "master_key",
            "The key is in the data directory: it protects copies of the database alone, \
             not a theft of the whole volume.",
        )
    } else {
        Check::ok("master_key", "The key is kept outside the data directory.")
    }
}

fn backup(store: &Store) -> Check {
    let days = store.last_backup().map(|at| {
        SystemTime::now()
            .duration_since(at)
            .unwrap_or_default()
            .as_secs()
            / 86_400
    });
    match days {
        None => Check::warning(
            "backup",
            "backup_missing",
            "No backup found in the data directory. Run: tokenveil backup",
        ),
        Some(days) if days > OLD_BACKUP_DAYS => Check::warning(
            "backup",
            "backup_old",
            format!("The last backup is {days} days old."),
        )
        .about(vec![days.to_string()]),
        Some(_) => Check::ok("backup", "There is a recent backup."),
    }
}

fn setup(store: &Store) -> Check {
    match crate::api::setup::step(store) {
        Ok(None) => Check::ok("setup", "The installation is complete."),
        Ok(Some(_)) => Check::warning(
            "setup",
            "setup_unfinished",
            "The installation wizard is not finished. Open the application to resume it.",
        ),
        Err(error) => Check::error("setup", "database_unavailable", error.to_string()),
    }
}

/// Whether employees can chat at all, and what the providers answered last.
fn provider(store: &Store, imposed: Option<&[String]>) -> Result<Check, DbError> {
    let connections = store.connections()?;
    let personal = store
        .personal_rules(imposed)?
        .iter()
        .any(|rule| rule.enabled);
    if connections.is_empty() && !personal {
        return Ok(Check::warning(
            "provider",
            "nobody_can_chat",
            "Nobody can chat: connect the company contract, or let employees use their own \
             accounts.",
        ));
    }
    let failing: Vec<&CompanyConnection> = connections
        .iter()
        .filter(|connection| connection.state != ContractState::Ok)
        .collect();
    if failing.is_empty() {
        return Ok(Check::ok("provider", "AI accounts are available."));
    }
    let said: Vec<String> = failing
        .iter()
        .map(|connection| format!("{}: {}", connection.name, connection.detail))
        .collect();
    let names = failing.iter().map(|c| c.name.clone()).collect();
    Ok(Check::error(
        "provider",
        "connection_failing",
        format!("{}.", said.join("; ")),
    )
    .about(names))
}
