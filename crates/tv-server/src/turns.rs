//! Turns for slow work, so that one user cannot take the whole server.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Above this many users, those who wait for nothing are forgotten.
const SWEEP_ABOVE: usize = 1_000;

/// At most `all` at the same time, and `each` for each user.
pub struct Turns {
    all: Arc<Semaphore>,
    each: usize,
    users: Mutex<HashMap<String, Arc<Semaphore>>>,
}

/// Held by a user while they wait for the server and while they work.
pub struct Place(#[allow(dead_code)] OwnedSemaphorePermit);

/// Held while the work is done. The next one starts when it is dropped.
pub struct Turn(#[allow(dead_code)] OwnedSemaphorePermit);

impl Turns {
    pub fn new(all: usize, each: usize) -> Self {
        Self {
            all: Arc::new(Semaphore::new(all)),
            each,
            users: Mutex::default(),
        }
    }

    /// A place of this user, once one of theirs is free.
    pub async fn place(&self, username: &str) -> Place {
        loop {
            // The semaphores are never closed: this goes round once.
            if let Ok(permit) = self.of(username).acquire_owned().await {
                return Place(permit);
            }
        }
    }

    /// A turn of the server. Asking for a [`Place`] first is what keeps the
    /// others from waiting behind a single user.
    pub async fn turn(&self, _: &Place) -> Turn {
        loop {
            if let Ok(permit) = Arc::clone(&self.all).acquire_owned().await {
                return Turn(permit);
            }
        }
    }

    fn of(&self, username: &str) -> Arc<Semaphore> {
        let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
        if users.len() > SWEEP_ABOVE {
            // A place that is taken or waited for holds its semaphore.
            users.retain(|_, places| Arc::strong_count(places) > 1);
        }
        let places = users.entry(username.to_owned());
        Arc::clone(places.or_insert_with(|| Arc::new(Semaphore::new(self.each))))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    async fn is_stuck(work: impl std::future::Future) -> bool {
        tokio::time::timeout(Duration::from_millis(20), work)
            .await
            .is_err()
    }

    #[tokio::test]
    async fn one_user_never_takes_every_turn() {
        let turns = Turns::new(2, 1);
        let alice = turns.place("alice").await;
        let work = turns.turn(&alice).await;
        assert!(is_stuck(turns.place("alice")).await);

        let bob = turns.place("bob").await;
        let others = turns.turn(&bob).await;
        let carol = turns.place("carol").await;
        assert!(is_stuck(turns.turn(&carol)).await, "two at the same time");
        drop(others);
        assert!(!is_stuck(turns.turn(&carol)).await);

        drop((work, alice));
        assert!(!is_stuck(turns.place("alice")).await);
    }

    #[tokio::test]
    async fn forgetting_users_does_not_give_them_a_second_place() {
        let turns = Turns::new(1, 1);
        let alice = turns.place("alice").await;
        for number in 0..=SWEEP_ABOVE + 1 {
            turns.place(&number.to_string()).await;
        }
        assert!(turns.users.lock().unwrap().len() < SWEEP_ABOVE);
        assert!(is_stuck(turns.place("alice")).await);
        drop(alice);
        assert!(!is_stuck(turns.place("alice")).await);
    }
}
