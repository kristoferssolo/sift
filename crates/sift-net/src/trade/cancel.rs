//! Cancellation of a price check by a newer one
//!
//! Every price check takes the next generation number. A check in flight
//! stops at its next wait, or abandons its request, as soon as the
//! generation moves on.

use std::{
    future::{self, Future, poll_fn},
    pin::pin,
    task::Poll,
};

use tokio::sync::watch;

/// The generation a flow belongs to, and the channel that announces newer
/// ones
pub(super) struct Cancel {
    receiver: watch::Receiver<u64>,
    generation: u64,
}

/// The flow was cancelled
pub(super) struct Cancelled;

impl Cancel {
    pub(super) const fn new(receiver: watch::Receiver<u64>, generation: u64) -> Self {
        Self {
            receiver,
            generation,
        }
    }

    pub(super) fn is_cancelled(&self) -> bool {
        *self.receiver.borrow() != self.generation
    }

    /// Resolves once a newer generation starts
    async fn cancelled(&mut self) {
        while !self.is_cancelled() {
            if self.receiver.changed().await.is_err() {
                // The client is gone, so no newer generation can start
                future::pending::<()>().await;
            }
        }
    }

    /// Run `future` until it finishes or the flow is cancelled
    ///
    /// `future` is polled first, so a result that is ready wins over a
    /// cancellation that arrives at the same time.
    pub(super) async fn race<F: Future>(&mut self, future: F) -> Result<F::Output, Cancelled> {
        let mut future = pin!(future);
        let mut cancelled = pin!(self.cancelled());
        poll_fn(|cx| {
            if let Poll::Ready(output) = future.as_mut().poll(cx) {
                return Poll::Ready(Ok(output));
            }
            if cancelled.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(Cancelled));
            }
            Poll::Pending
        })
        .await
    }
}
