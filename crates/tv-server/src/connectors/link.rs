//! The connectors in use: the account of each user, the tools that a server
//! describes right now, and the calls.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::address::Clients;
use super::definition::Definition;
use super::mcp::{self, Manner, Peer, Said};
use super::oauth::{Account, Departure, Flows, Return};
use super::{Auth, Server, Trouble};
use crate::error::{ApiError, ApiResult};
use crate::settings::Secret;
use crate::state::ServerState;
use crate::store::{Left, User};

/// How long a list of tools is believed.
const LISTED: Duration = Duration::from_secs(300);
const REMEMBERED: usize = 1_000;

type Key = (i64, String);

#[derive(Default)]
pub struct Links {
    clients: Clients,
    flows: Flows,
    /// One renewal at a time: many services accept a refresh token once.
    renewals: Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>,
    lists: Mutex<HashMap<Key, List>>,
}

/// What a server described to one user.
#[derive(Clone)]
struct List {
    at: Instant,
    manner: Manner,
    digests: Arc<HashMap<String, String>>,
}

/// Why something about a connector could not be done.
#[derive(Debug)]
pub enum Failed {
    Trouble(Trouble),
    /// The fault is here.
    Here(ApiError),
}

impl From<Trouble> for Failed {
    fn from(trouble: Trouble) -> Self {
        Self::Trouble(trouble)
    }
}

impl From<ApiError> for Failed {
    fn from(error: ApiError) -> Self {
        Self::Here(error)
    }
}

impl From<Failed> for ApiError {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Trouble(trouble) => Self::bad_gateway(trouble.code(), trouble.explained()),
            Failed::Here(error) => error,
        }
    }
}

type Outcome<T> = Result<T, Failed>;

/// A call as the person saw it.
pub struct Call {
    pub connector: i64,
    pub tool: String,
    /// Digest of the description that was reviewed.
    pub digest: String,
    pub real_values: bool,
    /// The asker read it and agreed. Otherwise it leaves because the tool
    /// was classed as reading, which has to hold still.
    pub agreed: bool,
    pub arguments: Value,
}

enum Wanted<'a> {
    Tools,
    Call(&'a Manner, &'a Definition, &'a Value),
}

enum Given {
    Tools((Vec<Definition>, Manner)),
    Said(Said),
}

fn key(id: i64, username: &str) -> Key {
    (id, username.to_ascii_lowercase())
}

impl Links {
    fn renewal(&self, key: Key) -> Arc<tokio::sync::Mutex<()>> {
        let mut renewals = self.renewals.lock().unwrap_or_else(PoisonError::into_inner);
        // Those that nobody holds can go.
        if renewals.len() >= REMEMBERED {
            renewals.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        Arc::clone(renewals.entry(key).or_default())
    }

    fn list(&self, key: &Key) -> Option<List> {
        let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        let list = lists.get(key).filter(|list| list.at.elapsed() < LISTED);
        list.cloned()
    }

    fn remember(&self, key: Key, list: List) {
        let mut lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        if lists.len() >= REMEMBERED {
            lists.retain(|_, list| list.at.elapsed() < LISTED);
            if lists.len() >= REMEMBERED {
                lists.clear();
            }
        }
        lists.insert(key, list);
    }

    fn forget_all(&self, connector: i64) {
        let mut lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        lists.retain(|(id, _), _| *id != connector);
    }

    fn forget(&self, key: &Key) {
        let mut lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        lists.remove(key);
    }
}

impl ServerState {
    /// What goes into the header of a request, `None` for a server that asks
    /// for nothing. `refused` is a token that the server no longer takes.
    async fn connector_token(
        &self,
        server: &Server,
        username: &str,
        refused: Option<&Secret>,
    ) -> Outcome<Option<Secret>> {
        let id = server.id;
        match server.auth {
            Auth::None => return Ok(None),
            Auth::Key => {
                let key = self.run(move |store| store.connector_key(id)).await?;
                return match key {
                    Some(key) if refused.is_none() => Ok(Some(key)),
                    _ => Err(Trouble::SignIn.into()),
                };
            }
            Auth::Account => {}
        }
        let renewal = self.links().renewal(key(id, username));
        let _one_at_a_time = renewal.lock().await;
        let name = username.to_owned();
        let account = self
            .run(move |store| store.connector_account(id, &name))
            .await?;
        let mut account = account.ok_or(Trouble::SignIn)?;
        let token = account.token().cloned();
        let same = match (&token, refused) {
            (Some(token), Some(refused)) => token.expose() == refused.expose(),
            _ => false,
        };
        if account.is_fresh() && !same {
            return Ok(token);
        }
        // A host that was allowed then may not be any more.
        account.allow(&server.private_hosts);
        let http = self.links().clients.get(&account.inside())?;
        let renewed = account.renew(&http).await;
        let name = username.to_owned();
        match renewed {
            Ok(()) => {
                let token = account.token().cloned();
                let kept = self
                    .run(move |store| {
                        let kept = store.renew_account(id, &name, &account)?;
                        Ok((!kept).then_some(account))
                    })
                    .await?;
                match kept {
                    None => Ok(token),
                    // Disconnected in the meantime: nobody else knows these.
                    Some(account) => {
                        self.revoke_accounts([account]);
                        Err(Trouble::SignIn.into())
                    }
                }
            }
            Err(Trouble::SignIn) => {
                // The service takes it no more: the user sees that they have
                // to connect again.
                self.run(move |store| store.disconnect_account(id, &name))
                    .await?;
                Err(Trouble::SignIn.into())
            }
            Err(trouble) => Err(trouble.into()),
        }
    }

    /// Asks the server with a token, and once more with a new one when it did
    /// not take the first.
    async fn ask_connector(
        &self,
        server: &Server,
        username: &str,
        wanted: Wanted<'_>,
    ) -> Outcome<Given> {
        let inside = server.inside();
        let http = self.links().clients.get(&inside)?;
        let mut token = self.connector_token(server, username, None).await?;
        // For both attempts together.
        let until = tokio::time::Instant::now() + mcp::CALLING;
        for last in [false, true] {
            let peer = Peer {
                client: &http,
                inside: &inside,
                url: &server.url,
                token: token.as_ref(),
            };
            let given = match &wanted {
                Wanted::Tools => mcp::tools(&peer).await.map(Given::Tools),
                Wanted::Call(manner, tool, arguments) => {
                    let said = mcp::call(&peer, manner, tool, arguments, until).await;
                    said.map(Given::Said)
                }
            };
            match given {
                Err(Trouble::SignIn) if !last => {
                    let refused = token.as_ref().ok_or(Trouble::SignIn)?;
                    token = self
                        .connector_token(server, username, Some(refused))
                        .await?;
                }
                other => return Ok(other?),
            }
        }
        Err(Trouble::SignIn.into())
    }

    /// Reads the tools that a server describes to `user`, and keeps them for
    /// the administrators.
    pub(crate) async fn list_connector(&self, server: &Server, user: &User) -> Outcome<()> {
        let key = key(server.id, &user.username);
        self.links().forget(&key);
        let given = self.ask_connector(server, &user.username, Wanted::Tools);
        let Given::Tools((tools, manner)) = given.await? else {
            return Err(Trouble::Unexpected.into());
        };
        let digests = tools.iter();
        let digests = digests.map(|tool| (tool.name.clone(), tool.digest.clone()));
        let list = List {
            at: Instant::now(),
            manner,
            digests: Arc::new(digests.collect()),
        };
        let (id, admin) = (server.id, user.role == crate::store::Role::Admin);
        self.run(move |store| store.record_tools(id, &tools, admin))
            .await?;
        self.links().remember(key, list);
        Ok(())
    }

    /// Makes a call with the account of `user`, if everything is still as it
    /// was when it was shown.
    pub(crate) async fn call_connector(&self, user: &User, call: &Call) -> Outcome<Said> {
        let (id, name) = (call.connector, call.tool.clone());
        let (server, tool) = self
            .run(move |store| {
                let tools = store.connector_tools(id)?;
                let tool = tools.into_iter().find(|tool| tool.definition.name == name);
                Ok((store.connector(id)?, tool))
            })
            .await?;
        let server = server.filter(|server| server.enabled);
        let server = server.ok_or(Trouble::Closed)?;
        let tool = tool.ok_or(Trouble::Closed)?;
        let unseen = !call.agreed && !tool.reads;
        if !tool.usable || unseen || server.real_values != call.real_values {
            return Err(Trouble::Closed.into());
        }
        if !tool.current || tool.definition.digest != call.digest {
            return Err(Trouble::ToolChanged.into());
        }
        let key = key(id, &user.username);
        for last in [false, true] {
            if self.links().list(&key).is_none() {
                self.list_connector(&server, user).await?;
            }
            let list = self.links().list(&key).ok_or(Trouble::Unexpected)?;
            if list.digests.get(&call.tool) != Some(&call.digest) {
                return Err(Trouble::ToolChanged.into());
            }
            let wanted = Wanted::Call(&list.manner, &tool.definition, &call.arguments);
            match self.ask_connector(&server, &user.username, wanted).await {
                Ok(Given::Said(said)) => return Ok(said),
                Ok(Given::Tools(_)) => break,
                // The server forgot the session, and did nothing.
                Err(Failed::Trouble(Trouble::SessionOver)) if !last => self.links().forget(&key),
                Err(failed) => return Err(failed),
            }
        }
        Err(Trouble::Unexpected.into())
    }

    /// Where `username` signs in at a connector.
    pub(crate) async fn start_connection(
        &self,
        server: &Server,
        username: &str,
        redirect_uri: String,
    ) -> Outcome<String> {
        let id = server.id;
        let client = self.run(move |store| store.connector_client(id)).await?;
        let http = self.links().clients.get(&server.inside())?;
        let flows = &self.links().flows;
        let Departure { url, client } = flows
            .start(&http, server, client, username, redirect_uri)
            .await?;
        self.run(move |store| store.save_connector_client(id, &client))
            .await?;
        Ok(url)
    }

    /// Keeps the account with which a user comes back. Returns its connector.
    pub(crate) async fn finish_connection(&self, back: &Return, user: &User) -> Outcome<Server> {
        let flow = self.links().flows.take(back, &user.username)?;
        let id = flow.connector();
        let server = self.run(move |store| store.connector(id)).await?;
        let server = server
            .filter(|server| server.enabled || user.role == crate::store::Role::Admin)
            .ok_or(Trouble::Closed)?;
        let http = self.links().clients.get(&server.inside())?;
        let account = flow.finish(&http, &server, back).await?;
        let username = user.username.clone();
        let before = self
            .run(move |store| store.connect_account(id, &username, &account))
            .await?;
        self.revoke_accounts(before);
        self.links().forget(&key(id, &user.username));
        Ok(server)
    }

    /// Asks the sign-in services to forget accounts that are gone from here.
    /// Nobody waits for them.
    pub(crate) fn revoke_accounts(&self, accounts: impl IntoIterator<Item = Account>) {
        for account in accounts {
            match self.links().clients.get(&account.inside()) {
                Ok(http) => drop(tokio::spawn(async move { account.revoke(&http).await })),
                Err(_) => tracing::warn!("the account of a connector could not be revoked"),
            }
        }
    }

    /// What the connectors of somebody who left still had.
    pub(crate) fn forget_connectors(&self, left: Left) {
        let name = left.username.to_ascii_lowercase();
        let mut lists = self
            .links()
            .lists
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        lists.retain(|(_, user), _| *user != name);
        drop(lists);
        self.revoke_accounts(left.connectors);
    }

    /// The tools are asked for again before the next call.
    pub(crate) fn forget_connector(&self, id: i64) {
        self.links().forget_all(id);
    }

    pub(crate) async fn disconnect(&self, id: i64, username: &str) -> ApiResult<bool> {
        let name = username.to_owned();
        let account = self
            .run(move |store| store.disconnect_account(id, &name))
            .await?;
        self.links().forget(&key(id, username));
        let known = account.is_some();
        self.revoke_accounts(account);
        Ok(known)
    }
}
