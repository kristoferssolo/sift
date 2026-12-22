//! The switch that stops the fetcher's background refreshes
//!
//! A [`Refresher`](crate::pricing::Refresher) closes it when it stops and
//! opens it when the service starts again. A refresh waits for the next
//! close, counted rather than read as a flag, so a stop followed at once by
//! a start still stops it.
use std::future::Future;

use tokio::sync::watch;

/// Whether background refreshes may run, and how many times they were
/// stopped
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    closed: bool,
    /// Bumped on every close, so a refresh started before it stops even if
    /// the service opens again before the refresh notices
    closes: u64,
}

/// The switch a [`Refresher`](crate::pricing::Refresher) uses to stop and
/// allow the fetcher's background refreshes
#[derive(Clone, Debug, Default)]
pub(super) struct Switch(watch::Sender<Run>);

impl Switch {
    /// Stop background refreshes in flight and start no new ones
    pub(super) fn close(&self) {
        self.0.send_modify(|run| {
            run.closed = true;
            run.closes = run.closes.wrapping_add(1);
        });
    }

    /// Allow new background refreshes
    pub(super) fn open(&self) {
        self.0.send_modify(|run| run.closed = false);
    }

    /// A future that resolves at the next close, or `None` while closed
    ///
    /// The state is read once, so a close racing this call either makes it
    /// return `None` or resolves the future.
    pub(super) fn on_close(&self) -> Option<impl Future<Output = ()> + Send + 'static> {
        let mut run = self.0.subscribe();
        let Run { closed, closes } = *run.borrow_and_update();
        (!closed).then_some(async move {
            let _ = run.wait_for(|run| run.closes != closes).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{future::Future, pin::pin, task::Context};

    use super::*;

    fn is_ready(future: impl Future<Output = ()>) -> bool {
        pin!(future)
            .poll(&mut Context::from_waker(std::task::Waker::noop()))
            .is_ready()
    }

    #[test]
    fn a_closed_switch_admits_nothing_and_a_close_stops_what_it_admitted() {
        let switch = Switch::default();
        let admitted = switch.on_close().unwrap();
        switch.close();
        assert!(switch.on_close().is_none());
        // Opening again does not revive what the close stopped
        switch.open();
        assert!(is_ready(admitted));
        assert!(!is_ready(switch.on_close().unwrap()));
    }
}
