//! A set of reusable objects.

use std::ops::{Deref, DerefMut};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

pub(crate) struct Pool<T> {
    idle: Mutex<Vec<T>>,
    returned: Condvar,
}

impl<T> Pool<T> {
    pub(crate) fn new(items: Vec<T>) -> Self {
        Self {
            idle: Mutex::new(items),
            returned: Condvar::new(),
        }
    }

    pub(crate) fn add(&self, item: T) {
        lock(&self.idle).push(item);
        self.returned.notify_one();
    }

    /// Waits until an item is idle and borrows it.
    pub(crate) fn take(&self) -> Taken<'_, T> {
        let mut idle = lock(&self.idle);
        loop {
            if let Some(item) = idle.pop() {
                return Taken {
                    item: Some(item),
                    pool: self,
                };
            }
            idle = self
                .returned
                .wait(idle)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Puts the item back when dropped, even after a panic.
pub(crate) struct Taken<'p, T> {
    item: Option<T>,
    pool: &'p Pool<T>,
}

impl<T> Deref for Taken<'_, T> {
    type Target = T;

    #[allow(clippy::expect_used)]
    fn deref(&self) -> &T {
        self.item.as_ref().expect("item present until dropped")
    }
}

impl<T> DerefMut for Taken<'_, T> {
    #[allow(clippy::expect_used)]
    fn deref_mut(&mut self) -> &mut T {
        self.item.as_mut().expect("item present until dropped")
    }
}

impl<T> Drop for Taken<'_, T> {
    fn drop(&mut self) {
        if let Some(item) = self.item.take() {
            lock(&self.pool.idle).push(item);
            self.pool.returned.notify_one();
        }
    }
}

/// A panic elsewhere never leaves the protected data half written here.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
