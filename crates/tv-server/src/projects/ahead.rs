//! Analyses new knowledge before it is needed: it is slow on a long text, and
//! the result is remembered, so the next message does not wait.
//!
//! Nothing depends on it. What was skipped or failed is analysed with the next
//! message, which is blocked if that fails.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use tokio::sync::Semaphore;

use crate::state::ServerState;

/// Texts analysed at the same time for the whole server, one for each user.
/// Few: the messages of everybody need the same engine.
const AT_ONCE: usize = 2;
/// Items that can wait for each user, as many as in a full project. The
/// following ones are skipped.
const WAITING: usize = 200;

/// Project and item. The text itself is read again when its turn comes: it
/// would fill the memory, and it may be gone by then.
type Item = (i64, i64);

pub struct Ahead {
    /// One entry for each user whose items are being analysed.
    queues: Mutex<HashMap<String, VecDeque<Item>>>,
    turns: Semaphore,
}

impl Default for Ahead {
    fn default() -> Self {
        Self {
            queues: Mutex::default(),
            turns: Semaphore::new(AT_ONCE),
        }
    }
}

impl Ahead {
    /// Returns whether somebody must start to work for this user.
    fn add(&self, username: &str, item: Item) -> bool {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        match queues.get_mut(username) {
            Some(queue) => {
                if queue.len() < WAITING {
                    queue.push_back(item);
                }
                false
            }
            None => {
                queues.insert(username.to_owned(), VecDeque::from([item]));
                true
            }
        }
    }

    /// `None` ends the work for this user.
    fn next(&self, username: &str) -> Option<Item> {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let next = queues.get_mut(username)?.pop_front();
        if next.is_none() {
            queues.remove(username);
        }
        next
    }
}

impl ServerState {
    pub(crate) fn analyse_ahead(&self, username: &str, project: i64, item: i64) {
        if !self.ahead().add(username, (project, item)) {
            return;
        }
        let (state, username) = (self.clone(), username.to_owned());
        tokio::spawn(async move {
            while let Some((project, item)) = state.ahead().next(&username) {
                let _turn = state.ahead().turns.acquire().await;
                let reader = username.clone();
                let read = state.run(move |store| store.item(&reader, project, item));
                // Deleted, or closed to the user, in the meantime.
                let Ok(Ok((item, content))) = read.await else {
                    continue;
                };
                for said in super::item_texts(&item.name, &content) {
                    let _ = state.find_sensitive(&username, vec![said]).await;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_user_has_one_worker_and_a_short_queue() {
        let ahead = Ahead::default();
        assert!(ahead.add("alice", (1, 0)));
        for item in 1..WAITING as i64 + 50 {
            assert!(!ahead.add("alice", (1, item)), "one worker");
        }
        assert!(ahead.add("bob", (2, 0)), "another user does not wait");
        let count = std::iter::from_fn(|| ahead.next("alice")).count();
        assert_eq!(count, WAITING);
        assert!(ahead.add("alice", (1, 0)), "the worker is gone");
    }
}
