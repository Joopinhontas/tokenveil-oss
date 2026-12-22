//! Admission of heavy analyses.
//!
//! The analysis of a large text holds processors and memory for a long time:
//! a few of them at the same time can take the whole machine. From
//! [`AdmissionLimits::heavy_bytes`] of new text, an analysis needs a
//! [`Pass`]: at most [`AdmissionLimits::permits`] run at the same time, at
//! most [`AdmissionLimits::queue`] wait for their turn, each for
//! [`AdmissionLimits::wait`] at most. An analysis that gets no pass is refused
//! with [`Busy`]: it is not run and nothing is sent. Admission never fails
//! open.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many heavy analyses run and wait at the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdmissionLimits {
    /// Bytes of text to analyse from which an analysis is heavy. Texts whose
    /// analysis is remembered do not count.
    pub heavy_bytes: usize,
    /// Heavy analyses at the same time. At least one.
    pub permits: usize,
    /// Heavy analyses that may wait for a pass. Beyond, they are refused at
    /// once.
    pub queue: usize,
    /// Longest wait for a pass.
    pub wait: Duration,
}

impl AdmissionLimits {
    /// 128 KiB: a long message or a tool result is below, a pasted book or a
    /// whole repository is above.
    pub const DEFAULT_HEAVY_BYTES: usize = 128 << 10;
    pub const DEFAULT_WAIT: Duration = Duration::from_secs(60);
    /// What a refused client is told to wait before it tries again.
    pub const RETRY_AFTER: Duration = Duration::from_secs(30);

    /// One heavy analysis for four processors, between one and four. A heavy
    /// analysis uses up to four processors and a few hundred megabytes: four
    /// of them stay within the 3 GB recommended for the server.
    pub fn for_processors(processors: usize) -> Self {
        let permits = (processors / 4).clamp(1, 4);
        Self {
            heavy_bytes: Self::DEFAULT_HEAVY_BYTES,
            permits,
            queue: permits * 8,
            wait: Self::DEFAULT_WAIT,
        }
    }

    /// [`Self::for_processors`] with the processors of this machine.
    pub fn for_this_machine() -> Self {
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        Self::for_processors(processors)
    }
}

impl Default for AdmissionLimits {
    fn default() -> Self {
        Self::for_this_machine()
    }
}

/// A heavy analysis was refused: too many run or wait already. Nothing was
/// analysed or sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the server is busy with other large analyses")]
pub struct Busy {
    /// When to try again.
    pub retry_after: Duration,
}

#[derive(Default)]
struct Slots {
    running: usize,
    waiting: usize,
}

/// Gives passes to heavy analyses. One for the whole process, shared by
/// everything that analyses.
pub struct Admission {
    limits: AdmissionLimits,
    slots: Mutex<Slots>,
    freed: Condvar,
}

impl std::fmt::Debug for Admission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Admission")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// Held while a heavy analysis runs. The next one in the queue starts when it
/// is dropped. A light analysis gets one that holds nothing.
#[must_use = "the analysis is only admitted while its pass is held"]
pub struct Pass(Option<Arc<Admission>>);

impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Pass").field(&self.0.is_some()).finish()
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        if let Some(admission) = self.0.take() {
            admission.lock().running -= 1;
            admission.freed.notify_one();
        }
    }
}

impl Admission {
    /// `permits` below one counts as one.
    pub fn new(limits: AdmissionLimits) -> Self {
        Self {
            limits: AdmissionLimits {
                permits: limits.permits.max(1),
                ..limits
            },
            slots: Mutex::default(),
            freed: Condvar::new(),
        }
    }

    pub fn limits(&self) -> AdmissionLimits {
        self.limits
    }

    /// A pass for an analysis of `bytes` of new text, at once when it is
    /// light. Waits for a heavy one, so call it from a blocking thread.
    pub fn admit(self: &Arc<Self>, bytes: usize) -> Result<Pass, Busy> {
        if bytes < self.limits.heavy_bytes {
            return Ok(Pass(None));
        }
        let busy = Busy {
            retry_after: AdmissionLimits::RETRY_AFTER,
        };
        let mut slots = self.lock();
        if slots.running < self.limits.permits {
            slots.running += 1;
            return Ok(Pass(Some(Arc::clone(self))));
        }
        if slots.waiting >= self.limits.queue {
            return Err(busy);
        }
        slots.waiting += 1;
        let deadline = Instant::now() + self.limits.wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                slots.waiting -= 1;
                return Err(busy);
            }
            slots = match self.freed.wait_timeout(slots, left) {
                Ok((slots, _)) => slots,
                Err(poisoned) => poisoned.into_inner().0,
            };
            if slots.running < self.limits.permits {
                slots.waiting -= 1;
                slots.running += 1;
                return Ok(Pass(Some(Arc::clone(self))));
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Slots> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::mpsc;
    use std::thread;

    use super::*;

    fn admission(permits: usize, queue: usize, wait: Duration) -> Arc<Admission> {
        Arc::new(Admission::new(AdmissionLimits {
            heavy_bytes: 100,
            permits,
            queue,
            wait,
        }))
    }

    #[test]
    fn light_analyses_never_wait() {
        let admission = admission(1, 0, Duration::ZERO);
        let _heavy = admission.admit(100).unwrap();
        for _ in 0..1_000 {
            drop(admission.admit(99).unwrap());
        }
    }

    #[test]
    fn heavy_analyses_beyond_the_queue_are_refused_at_once() {
        let admission = admission(2, 0, Duration::from_secs(60));
        let (_a, _b) = (
            admission.admit(100).unwrap(),
            admission.admit(1 << 20).unwrap(),
        );
        let start = Instant::now();
        let refused = admission.admit(100).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(refused.retry_after, AdmissionLimits::RETRY_AFTER);
    }

    #[test]
    fn a_heavy_analysis_waits_for_a_pass_then_gives_up() {
        let admission = admission(1, 1, Duration::from_millis(50));
        let held = admission.admit(100).unwrap();
        assert!(admission.admit(100).is_err(), "nobody gave the pass back");
        drop(held);
        let _again = admission.admit(100).unwrap();
    }

    #[test]
    fn a_pass_given_back_goes_to_who_waits() {
        let admission = admission(1, 1, Duration::from_secs(30));
        let held = admission.admit(100).unwrap();
        let (sent, got) = mpsc::channel();
        let waiting = Arc::clone(&admission);
        let waiter = thread::spawn(move || {
            let pass = waiting.admit(100);
            sent.send(pass.is_ok()).unwrap();
            pass
        });
        while admission.lock().waiting == 0 {
            thread::yield_now();
        }
        // The queue is full: a third one is refused at once.
        assert!(admission.admit(100).is_err());
        assert!(got.try_recv().is_err(), "admitted before the pass was free");
        drop(held);
        assert!(got.recv().unwrap());
        drop(waiter.join().unwrap());
        assert_eq!(admission.lock().running, 0);
        assert_eq!(admission.lock().waiting, 0);
    }

    #[test]
    fn defaults_follow_the_processors() {
        let permits = |n| AdmissionLimits::for_processors(n).permits;
        assert_eq!(
            [permits(1), permits(4), permits(8), permits(16), permits(64)],
            [1, 1, 2, 4, 4]
        );
        let zero = Admission::new(AdmissionLimits {
            permits: 0,
            ..AdmissionLimits::for_processors(1)
        });
        assert_eq!(zero.limits().permits, 1);
    }
}
