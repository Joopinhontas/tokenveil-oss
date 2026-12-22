//! Limits on guessing, in memory: the server is a single process.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Above this many keys, expired ones are removed at each new attempt.
const SWEEP_ABOVE: usize = 10_000;

/// Counts attempts per key over a sliding window.
pub struct Throttle {
    limit: usize,
    window: Duration,
    attempts: Mutex<HashMap<String, Vec<Instant>>>,
}

impl Throttle {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            attempts: Mutex::default(),
        }
    }

    /// Counts an attempt before it is checked, so that parallel guesses cannot
    /// slip through. When over the limit, returns the seconds to wait.
    pub fn attempt(&self, key: &str) -> Result<(), u64> {
        self.attempt_at(key, Instant::now())
    }

    fn attempt_at(&self, key: &str, now: Instant) -> Result<(), u64> {
        let recent = |at: &Instant| now.duration_since(*at) < self.window;
        let mut attempts = self.attempts.lock().unwrap_or_else(PoisonError::into_inner);
        if attempts.len() > SWEEP_ABOVE {
            attempts.retain(|_, times| times.iter().any(recent));
        }
        let times = attempts.entry(key.to_owned()).or_default();
        times.retain(recent);
        if times.len() >= self.limit {
            let wait = self.window.saturating_sub(now.duration_since(times[0]));
            return Err(wait.as_secs() + 1);
        }
        times.push(now);
        Ok(())
    }

    /// Forgets the last attempt, when it turned out not to be a guess. The
    /// others still count.
    pub fn take_back(&self, key: &str) {
        let mut attempts = self.attempts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(times) = attempts.get_mut(key) {
            times.pop();
        }
    }

    /// Forgets the attempts after a success.
    pub fn clear(&self, key: &str) {
        self.attempts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(900);

    #[test]
    fn blocks_at_the_limit_then_opens_again() {
        let throttle = Throttle::new(2, WINDOW);
        let start = Instant::now();
        assert!(throttle.attempt_at("a", start).is_ok());
        assert!(throttle.attempt_at("a", start).is_ok());
        assert_eq!(throttle.attempt_at("a", start), Err(901));
        assert!(throttle.attempt_at("b", start).is_ok(), "keys are separate");
        assert!(throttle.attempt_at("a", start + WINDOW).is_ok());
        throttle.clear("a");
        assert!(throttle.attempt_at("a", start).is_ok());
        assert!(throttle.attempt_at("a", start).is_ok());
        throttle.take_back("a");
        assert!(throttle.attempt_at("a", start).is_ok());
        assert!(throttle.attempt_at("a", start).is_err(), "only one is");
    }
}
