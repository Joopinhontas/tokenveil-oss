//! What happens in a conversation right now: the reply being written, who is
//! typing, and the news for those who follow it.
//!
//! Nothing here queues up. Each room holds its latest state only, followers
//! read it at their own pace, and the messages themselves are read from the
//! database, with the right to read them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::{mpsc, watch};

use crate::error::{ApiError, ApiResult};
use crate::tools::code::Report;

/// Streams of one user: every tab on a conversation holds one.
const STREAMS_PER_USER: usize = 10;
const STREAMS: usize = 1_000;
/// Somebody who stopped typing without sending is forgotten after this.
const TYPING: Duration = Duration::from_secs(6);
/// Above this many rooms, those that nobody uses are forgotten.
const SWEEP_ABOVE: usize = 1_000;
/// Time left to a reply that was stopped, or written whole, to be stored.
const ENDING: Duration = Duration::from_secs(3);
/// Time between a call that is stored and its place for reports.
const OPENING: Duration = Duration::from_secs(1);

/// The reply being written in a conversation.
pub struct Running {
    /// Tells two replies of the same room apart.
    pub number: u64,
    pub asker: String,
    /// Identifier of the question, once it is stored.
    pub question: Option<i64>,
    /// Everything written so far.
    pub text: String,
    /// What was asked of the tools, as the readers see it.
    pub steps: Arc<Vec<Value>>,
    stopped: bool,
    /// Written whole, and about to be stored.
    ending: bool,
    call: Option<Call>,
}

/// A program that waits for the page of the asker.
struct Call {
    step: i64,
    /// The page that took it: the other windows of the same user leave it.
    page: Option<String>,
    reports: mpsc::Sender<Report>,
}

/// Reports of a page that were not read yet.
const REPORTS: usize = 16;

/// Why the last reply did not come. Cleared by the next question.
#[derive(Clone)]
pub struct Failure {
    pub number: u64,
    pub asker: String,
    pub error: ApiError,
}

#[derive(Default)]
pub struct Now {
    /// Grows with each change of the stored conversation.
    pub news: u64,
    pub running: Option<Running>,
    pub failure: Option<Failure>,
    replies: u64,
    typing: Vec<(String, Instant)>,
}

impl Now {
    /// Who is typing besides `username`, and when the first of them expires.
    pub fn typing(&self, username: &str) -> (Vec<String>, Option<Instant>) {
        let now = Instant::now();
        let others = self
            .typing
            .iter()
            .filter(|(name, until)| *until > now && !name.eq_ignore_ascii_case(username));
        let names = others.clone().map(|(name, _)| name.clone()).collect();
        (names, others.map(|(_, until)| *until).min())
    }

    fn not_typing(&mut self, username: &str) {
        let now = Instant::now();
        self.typing
            .retain(|(name, until)| *until > now && !name.eq_ignore_ascii_case(username));
    }
}

#[derive(Default)]
pub struct Room(watch::Sender<Now>);

impl Room {
    pub fn follow(&self) -> watch::Receiver<Now> {
        self.0.subscribe()
    }

    /// Tells the followers to read the stored conversation again.
    pub fn news(&self) {
        self.0.send_modify(|now| now.news += 1);
    }

    pub fn types(&self, username: &str) {
        self.0.send_modify(|now| {
            now.not_typing(username);
            now.typing
                .push((username.to_owned(), Instant::now() + TYPING));
        });
    }

    /// Asks the running reply to stop. Returns false when `username` may not:
    /// it is somebody else's, and they do not keep the conversation.
    pub fn stop(&self, username: &str, keeper: bool) -> bool {
        let mut allowed = true;
        self.0.send_if_modified(|now| {
            let Some(running) = &mut now.running else {
                return false;
            };
            allowed = keeper || running.asker.eq_ignore_ascii_case(username);
            if allowed {
                running.stopped = true;
            }
            allowed
        });
        allowed
    }

    /// A call is stored a moment before it opens: a page that reads it in
    /// between and answers at once waits for that moment.
    pub async fn opened(&self, username: &str, step: i64) {
        let mut now = self.follow();
        let open = |now: &Now| {
            let running = now.running.as_ref();
            let mine = running.filter(|r| r.asker.eq_ignore_ascii_case(username));
            mine.is_none_or(|r| r.call.as_ref().is_some_and(|call| call.step >= step))
        };
        // Still closed: `report` says so.
        let _ = tokio::time::timeout(OPENING, now.wait_for(open)).await;
    }

    /// Hands over what a page says about the program it was asked to run.
    pub fn report(&self, username: &str, step: i64, page: &str, report: Report) -> ApiResult<()> {
        let mut answer = Err(ApiError::gone("This program is not waited for any more."));
        self.0.send_if_modified(|now| {
            let running = now.running.as_mut();
            let mine = running.filter(|r| r.asker.eq_ignore_ascii_case(username));
            let call = mine.and_then(|r| r.call.as_mut());
            if let Some(call) = call.filter(|call| call.step == step) {
                let owner = call.page.get_or_insert_with(|| page.to_owned());
                answer = if owner != page {
                    Err(ApiError::conflict(
                        "taken",
                        "Another window already runs this program.",
                    ))
                } else {
                    let sent = call.reports.try_send(report);
                    sent.map_err(|_| ApiError::gone("This program is not waited for any more."))
                };
            }
            false
        });
        answer
    }

    /// Takes the only place for a reply, if it is free.
    fn take(self: &Arc<Self>, asker: &str) -> Option<Slot> {
        let mut number = None;
        self.0.send_if_modified(|now| {
            if now.running.is_some() {
                return false;
            }
            now.replies += 1;
            number = Some(now.replies);
            now.not_typing(asker);
            now.failure = None;
            now.running = Some(Running {
                number: now.replies,
                asker: asker.to_owned(),
                question: None,
                text: String::new(),
                steps: Arc::default(),
                stopped: false,
                ending: false,
                call: None,
            });
            true
        });
        Some(Slot {
            room: Arc::clone(self),
            number: number?,
        })
    }

    /// The place for a reply of `asker`. A reply that is about to end is
    /// waited for: one that was stopped or written whole, or any in a private
    /// conversation, where leaving the page is what stops it.
    pub async fn claim(self: &Arc<Self>, asker: &str, private: bool) -> ApiResult<Slot> {
        let busy = || {
            ApiError::conflict(
                "reply_in_progress",
                "An answer is being written in this conversation. Wait for its end.",
            )
        };
        let deadline = tokio::time::Instant::now() + ENDING;
        let mut now = self.follow();
        loop {
            if let Some(slot) = self.take(asker) {
                return Ok(slot);
            }
            let ends = |r: &Running| private || r.stopped || r.ending;
            if !now.borrow().running.as_ref().is_none_or(ends) {
                return Err(busy());
            }
            let free = now.wait_for(|now| now.running.is_none());
            match tokio::time::timeout_at(deadline, free).await {
                Ok(Ok(_)) => {}
                _ => return Err(busy()),
            }
        }
    }
}

/// Held from the question to the end of its reply.
pub struct Slot {
    room: Arc<Room>,
    number: u64,
}

impl Slot {
    fn change(&self, change: impl FnOnce(&mut Running)) {
        self.room.0.send_modify(|now| {
            if let Some(running) = now.running.as_mut().filter(|r| r.number == self.number) {
                change(running);
            }
        });
    }

    /// The question is stored.
    pub fn asked(&self, question: i64) {
        self.change(|running| running.question = Some(question));
        self.room.news();
    }

    pub fn write(&self, text: &str) {
        self.change(|running| running.text.push_str(text));
    }

    pub fn steps(&self, steps: Arc<Vec<Value>>) {
        self.change(|running| running.steps = steps);
    }

    /// Opens a call for the page of the asker. The one before is closed.
    pub fn call(&self, step: i64) -> mpsc::Receiver<Report> {
        let (reports, receiver) = mpsc::channel(REPORTS);
        self.change(|running| {
            running.call = Some(Call {
                step,
                page: None,
                reports,
            });
        });
        receiver
    }

    /// The reply is written whole. Followers may read it as soon as it is
    /// stored, a moment before `done`: who answers it at once waits for that
    /// moment instead of being refused.
    pub fn ending(&self) {
        self.change(|running| running.ending = true);
    }

    /// Waits until somebody stops the reply.
    pub async fn stopped(&self) {
        let mut now = self.room.follow();
        let stopped = |now: &Now| now.running.as_ref().is_none_or(|r| r.stopped);
        if now.wait_for(stopped).await.is_err() {
            std::future::pending().await
        }
    }

    /// The reply is stored, or there is none.
    pub fn done(self) {
        self.room.0.send_modify(|now| {
            now.news += 1;
            now.running = None;
        });
    }

    pub fn failed(self, error: ApiError) {
        self.room.0.send_modify(|now| {
            now.failure = now.running.take().map(|running| Failure {
                number: running.number,
                asker: running.asker,
                error,
            });
        });
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.room.0.send_if_modified(|now| {
            let mine = now
                .running
                .as_ref()
                .is_some_and(|r| r.number == self.number);
            if mine {
                now.running = None;
            }
            mine
        });
    }
}

#[derive(Default)]
pub struct Live {
    rooms: Mutex<HashMap<i64, Weak<Room>>>,
    streams: Arc<Mutex<HashMap<String, usize>>>,
}

impl Live {
    pub fn room(&self, conversation: i64) -> Arc<Room> {
        let mut rooms = self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(room) = rooms.get(&conversation).and_then(Weak::upgrade) {
            return room;
        }
        if rooms.len() >= SWEEP_ABOVE {
            rooms.retain(|_, room| room.strong_count() > 0);
        }
        let room = Arc::new(Room::default());
        rooms.insert(conversation, Arc::downgrade(&room));
        room
    }

    /// The room, when somebody is in it.
    pub fn known(&self, conversation: i64) -> Option<Arc<Room>> {
        let rooms = self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        rooms.get(&conversation)?.upgrade()
    }

    /// A seat for one more stream of this user.
    pub fn sit(&self, username: &str) -> ApiResult<Seat> {
        let name = username.to_ascii_lowercase();
        let mut streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        let all: usize = streams.values().sum();
        let mine = streams.get(&name).copied().unwrap_or_default();
        if all >= STREAMS || mine >= STREAMS_PER_USER {
            return Err(ApiError::too_many_streams());
        }
        streams.insert(name.clone(), mine + 1);
        Ok(Seat {
            streams: Arc::clone(&self.streams),
            name,
        })
    }
}

/// Counts an open stream until it ends.
pub struct Seat {
    streams: Arc<Mutex<HashMap<String, usize>>>,
    name: String,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = streams.get_mut(&self.name) {
            *count -= 1;
            if *count == 0 {
                streams.remove(&self.name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_reply_at_a_time() {
        let live = Live::default();
        let room = live.room(1);
        let slot = room.claim("alice", false).await.unwrap();
        let refused = room.claim("bob", false).await.err().unwrap();
        assert_eq!(refused.code(), "reply_in_progress");
        assert!(live.room(2).claim("bob", false).await.is_ok(), "elsewhere");

        assert!(!room.stop("bob", false), "somebody else's");
        assert!(room.stop("ALICE", false) && room.stop("carol", true));
        slot.stopped().await;
        // The next question waits for the end of a reply that was stopped.
        let next = {
            let room = Arc::clone(&room);
            tokio::spawn(async move { room.claim("bob", false).await.is_ok() })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!next.is_finished());
        slot.done();
        assert!(next.await.unwrap());
        assert!(room.claim("alice", false).await.is_ok(), "dropped, so free");
    }

    /// Its followers can read a stored reply just before its place is free.
    #[tokio::test]
    async fn who_answers_a_reply_that_is_being_stored_waits_for_its_end() {
        let room = Live::default().room(1);
        let slot = room.claim("alice", false).await.unwrap();
        assert!(room.claim("bob", false).await.is_err(), "still written");
        slot.ending();
        let next = {
            let room = Arc::clone(&room);
            tokio::spawn(async move { room.claim("bob", false).await.is_ok() })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!next.is_finished());
        slot.done();
        assert!(next.await.unwrap());
    }

    #[test]
    fn rooms_and_seats_leave_nothing_behind() {
        let live = Live::default();
        for id in 0..SWEEP_ABOVE as i64 * 3 {
            live.room(id);
        }
        assert!(live.rooms.lock().unwrap().len() <= SWEEP_ABOVE);
        assert!(live.known(1).is_none());

        let seats: Vec<Seat> = (0..STREAMS_PER_USER)
            .map(|_| live.sit("alice").unwrap())
            .collect();
        assert!(live.sit("Alice").is_err() && live.sit("bob").is_ok());
        drop(seats);
        assert!(live.sit("alice").is_ok());
        assert!(live.streams.lock().unwrap().is_empty());
    }

    #[test]
    fn the_server_has_a_limit_too() {
        let live = Live::default();
        let seats: Vec<Seat> = (0..STREAMS)
            .map(|n| live.sit(&format!("user{}", n / STREAMS_PER_USER)).unwrap())
            .collect();
        assert!(live.sit("somebody").is_err());
        drop(seats);
    }

    #[test]
    fn who_types_is_forgotten() {
        let room = Room::default();
        room.types("bob");
        room.types("Bob");
        room.types("alice");
        let now = room.follow();
        assert_eq!(now.borrow().typing("ALICE").0, ["Bob"]);
        room.0.send_modify(|now| now.typing[0].1 = Instant::now());
        assert!(now.borrow().typing("alice").0.is_empty());
    }
}
