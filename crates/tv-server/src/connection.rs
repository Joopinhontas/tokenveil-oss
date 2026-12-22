//! The network connection that carries a request. Whoever listens puts one in
//! the extensions of its requests, and closes it when asked to.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

use futures_util::task::AtomicWaker;

#[derive(Clone, Default)]
pub struct Connection(Arc<Line>);

#[derive(Default)]
struct Line {
    cut: AtomicBool,
    /// Whoever reads and writes the connection: one task.
    waker: AtomicWaker,
}

impl Connection {
    /// Asks for the end of the connection, whatever still waits to be read by
    /// the other side.
    pub fn cut(&self) {
        self.0.cut.store(true, Ordering::SeqCst);
        self.0.waker.wake();
    }

    /// Ready once the connection must be closed.
    pub fn poll_cut(&self, context: &Context<'_>) -> Poll<()> {
        self.0.waker.register(context.waker());
        if self.0.cut.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
