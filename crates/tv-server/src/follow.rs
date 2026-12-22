//! Following a conversation: the stream of what happens in it, and the right
//! to receive it, checked as long as it is open.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep, timeout, Instant};

use crate::api::conversations::described;
use crate::connection::Connection;
use crate::live::{Now, Room, Seat};
use crate::state::ServerState;

/// Rights are checked whenever one changes, and this often besides: a session
/// expires without a change.
const CHECK: Duration = Duration::from_secs(15);
/// A client that does not take an event within this time is cut. It comes
/// back with the last message it has.
const PATIENCE: Duration = Duration::from_secs(10);
/// Shortest time between two pieces of a reply.
const PACE: Duration = Duration::from_millis(80);

/// The right of somebody to receive a conversation, until it is lost.
pub struct Pass {
    state: ServerState,
    username: String,
    conversation: i64,
    /// Web session that receives. `None` for the work done in their name.
    token: Option<String>,
    rights: watch::Receiver<u64>,
    /// Something changed and no check has ended since. Waiting can be given up
    /// at any point: what was noticed must not be forgotten then.
    doubt: bool,
    checked: Instant,
}

impl Pass {
    /// Read the right itself after this call: a change in between is seen.
    pub fn new(
        state: &ServerState,
        username: &str,
        conversation: i64,
        token: Option<String>,
    ) -> Self {
        Self {
            state: state.clone(),
            username: username.to_owned(),
            conversation,
            token,
            rights: state.store().rights(),
            doubt: false,
            checked: Instant::now(),
        }
    }

    /// For a reply: it does not depend on one session of its asker.
    pub fn of_asker(state: &ServerState, username: &str, conversation: i64) -> Self {
        Self::new(state, username, conversation, None)
    }

    /// Whether the right holds now. An error means no.
    pub async fn holds(&mut self) -> bool {
        self.doubt = true;
        self.rights.mark_unchanged();
        let (username, token) = (self.username.clone(), self.token.clone());
        let conversation = self.conversation;
        let allowed = self
            .state
            .run(move |store| store.may_follow(&username, token.as_deref(), conversation))
            .await;
        let allowed = allowed.unwrap_or(false);
        self.checked = Instant::now();
        self.doubt = !allowed;
        allowed
    }

    /// To ask just before something is delivered: only costs a check when a
    /// right changed since the last one.
    pub async fn still(&mut self) -> bool {
        let changed = self.rights.has_changed().unwrap_or(true);
        if self.doubt || changed || self.checked.elapsed() > CHECK {
            return self.holds().await;
        }
        true
    }

    /// Returns once the right is lost.
    pub async fn lost(&mut self) {
        loop {
            if !self.doubt {
                tokio::select! {
                    _ = self.rights.changed() => {}
                    () = tokio::time::sleep_until(self.checked + CHECK) => {}
                }
                self.doubt = true;
            }
            if !self.holds().await {
                return;
            }
        }
    }
}

/// What happens in a conversation after the message `after`, as server-sent
/// events. The identifier of an event is that of the last message received:
/// coming back with it loses nothing and repeats nothing.
///
/// - `conversation`: its title and what the user may do, first and when they
///   change;
/// - `message`: a stored message;
/// - `ready`: every stored message was sent;
/// - `writing`: `{"asker", "question", "text", "steps"}` starts a reply,
///   `{"more"}` goes on with it, `{"steps"}` replaces what was asked of the
///   tools, `null` ends it;
/// - `failed`: the reply of this user did not come;
/// - `typing`: the names of those who are writing a message.
///
/// The stream ends without a word when the right to read is lost. The whole
/// connection ends when its client reads nothing.
pub fn follow(
    state: &ServerState,
    reader: Reader,
    pass: Pass,
    room: Arc<Room>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    // One event waits at most: the rest is read when the client is ready.
    let (sender, receiver) = mpsc::channel(1);
    let source = Source {
        state: state.clone(),
        username: reader.username,
        conversation: pass.conversation,
        room,
        last: reader.after,
        sender,
    };
    tokio::spawn(async move {
        // Given back when the client is cut, even if it holds the connection.
        let _seat = reader.seat;
        if let (Over::Stalled, Some(connection)) = (source.run().await, reader.connection) {
            connection.cut();
        }
    });
    let events = stream::unfold((receiver, pass), |(mut receiver, mut pass)| async move {
        let event = tokio::select! {
            biased;
            () = pass.lost() => return None,
            event = receiver.recv() => event?,
        };
        // It may have been prepared before a right was lost.
        if !pass.still().await {
            return None;
        }
        Some((Ok(event), (receiver, pass)))
    });
    Sse::new(events).keep_alive(KeepAlive::default())
}

/// Who follows a conversation.
pub struct Reader {
    pub username: String,
    pub seat: Seat,
    /// Closed when nothing is read.
    pub connection: Option<Connection>,
    /// Last message that was received.
    pub after: i64,
}

/// Reads the conversation for one stream.
struct Source {
    state: ServerState,
    username: String,
    conversation: i64,
    room: Arc<Room>,
    /// Last message sent.
    last: i64,
    sender: mpsc::Sender<Event>,
}

enum Over {
    /// The client is gone, or may not read any more.
    Gone,
    /// The client does not read.
    Stalled,
}

/// The part of [`Now`] that one client has not received yet.
struct View {
    news: u64,
    writing: Option<Writing>,
    failure: Option<(u64, Value)>,
    typing: Vec<String>,
    until: Option<std::time::Instant>,
}

struct Writing {
    number: u64,
    asker: String,
    question: i64,
    /// What follows the part already sent.
    text: String,
    length: usize,
    steps: Arc<Vec<Value>>,
}

impl Source {
    /// The client reads the end of the stream, and nothing else.
    async fn run(mut self) -> Over {
        match self.pump().await {
            Ok(never) => match never {},
            Err(over) => over,
        }
    }

    fn view(&self, now: &Now, sent: (u64, usize)) -> View {
        let (typing, until) = now.typing(&self.username);
        let writing = now.running.as_ref().and_then(|running| {
            let from = if running.number == sent.0 { sent.1 } else { 0 };
            Some(Writing {
                number: running.number,
                asker: running.asker.clone(),
                question: running.question?,
                text: running.text.get(from..).unwrap_or_default().to_owned(),
                length: running.text.len(),
                steps: Arc::clone(&running.steps),
            })
        });
        let mine = |asker: &str| asker.eq_ignore_ascii_case(&self.username);
        let failure = now.failure.as_ref().filter(|f| mine(&f.asker)).map(|f| {
            let error = json!({ "error": f.error.detail(), "code": f.error.code() });
            (f.number, error)
        });
        View {
            news: now.news,
            writing,
            failure,
            typing,
            until,
        }
    }

    async fn pump(&mut self) -> Result<Infallible, Over> {
        let mut changes = self.room.follow();
        let mut news = None;
        let mut head = Value::Null;
        // Last reply shown, and how much of it.
        let mut sent = (0, 0);
        let mut steps = Arc::default();
        // The last reply stored answers every question up to it.
        let mut answered = self.last;
        let mut failed = None;
        let mut typing = Vec::new();
        loop {
            let view = self.view(&changes.borrow_and_update(), sent);
            if news != Some(view.news) {
                let first = news.is_none();
                let replied = self.news(&mut head).await?;
                answered = replied.unwrap_or(answered);
                if first {
                    self.send("ready", &json!({})).await?;
                }
                news = Some(view.news);
            }
            let mut pause = Duration::ZERO;
            match view.writing.filter(|writing| writing.question > answered) {
                Some(writing) if writing.number != sent.0 => {
                    let start = json!({
                        "asker": writing.asker, "question": writing.question,
                        "text": writing.text, "steps": &*writing.steps,
                    });
                    self.send("writing", &start).await?;
                    sent = (writing.number, writing.length);
                    steps = writing.steps;
                }
                Some(writing) if !Arc::ptr_eq(&steps, &writing.steps) => {
                    let more = json!({ "more": writing.text, "steps": &*writing.steps });
                    self.send("writing", &more).await?;
                    sent.1 = writing.length;
                    steps = writing.steps;
                }
                Some(writing) if !writing.text.is_empty() => {
                    self.send("writing", &json!({ "more": writing.text }))
                        .await?;
                    sent.1 = writing.length;
                    pause = PACE;
                }
                None if sent.0 != 0 => {
                    self.send("writing", &Value::Null).await?;
                    sent = (0, 0);
                }
                _ => {}
            }
            if let Some((number, error)) = view.failure.filter(|f| failed != Some(f.0)) {
                self.send("failed", &error).await?;
                failed = Some(number);
            }
            if typing != view.typing {
                self.send("typing", &json!(view.typing)).await?;
                typing = view.typing;
            }
            sleep(pause).await;
            let expired = async {
                match view.until {
                    Some(until) => tokio::time::sleep_until(until.into()).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                changed = changes.changed() => changed.map_err(|_| Over::Gone)?,
                () = expired => {}
                () = self.sender.closed() => return Err(Over::Gone),
            }
        }
    }

    /// Sends what the database has that the client does not. Returns the last
    /// reply among it.
    async fn news(&mut self, head: &mut Value) -> Result<Option<i64>, Over> {
        let (username, id, after) = (self.username.clone(), self.conversation, self.last);
        let read = self
            .state
            .run(move |store| {
                let Some(thread) = store.thread(&username, id, after)? else {
                    return Ok(None);
                };
                let messages = described(store, &username, &thread)?;
                Ok(Some((thread, messages)))
            })
            .await;
        // The client comes back, and gets the reason in the usual way.
        let (thread, messages) = read.ok().flatten().ok_or(Over::Gone)?;
        let mut new = json!(thread.reach);
        new["title"] = json!(thread.title);
        if *head != new {
            self.send("conversation", &new).await?;
            *head = new;
        }
        let mut replied = None;
        for (message, shown) in thread.messages.iter().zip(messages) {
            self.last = message.id;
            self.send("message", &shown).await?;
            if !message.from_user {
                replied = Some(message.id);
            }
        }
        Ok(replied)
    }

    async fn send(&self, name: &str, data: &Value) -> Result<(), Over> {
        let event = Event::default()
            .event(name)
            .id(self.last.to_string())
            .data(data.to_string());
        match timeout(PATIENCE, self.sender.send(event)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(Over::Gone),
            Err(_) => Err(Over::Stalled),
        }
    }
}
