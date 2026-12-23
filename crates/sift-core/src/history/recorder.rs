//! The way from the price checker to the service

use tokio::sync::mpsc;

use crate::history::Event;

/// Changes that can wait for a slow database; at a few per check, far more
/// than a player causes in the seconds a write can take
const QUEUE: usize = 64;

/// Takes checks and prices for a
/// [`HistoryService`](crate::history::HistoryService)
#[derive(Clone, Debug)]
pub struct Recorder(mpsc::Sender<Event>);

/// Where the service reads what a [`Recorder`] took
#[derive(Debug)]
pub struct Events(pub(super) mpsc::Receiver<Event>);

/// Both ends of a new way to a service
#[must_use]
pub fn recorder() -> (Recorder, Events) {
    let (sender, receiver) = mpsc::channel(QUEUE);
    (Recorder(sender), Events(receiver))
}

impl Recorder {
    /// Pass `event` on without waiting; a price check never depends on it
    pub(crate) fn send(&self, event: Event) {
        if self.0.try_send(event).is_err() {
            tracing::warn!("the history is busy or gone; a price check is not recorded");
        }
    }
}
