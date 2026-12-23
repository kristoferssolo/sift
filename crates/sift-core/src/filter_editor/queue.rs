//! The way of filter requests to the editor, which loses none and keeps
//! their order
//!
//! A bounded channel drops requests or makes the sender wait when it is
//! full. A dropped Save leaves the user's work unsaved, and waiting would
//! hold up the core's other commands. So this queue always takes a request
//! at once. It stays small because the values of a drag share one place,
//! however long the drag is, and every other request is one user action.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use tokio::sync::mpsc;

use crate::filter_editor::FilterRequest;

type Queue = Mutex<VecDeque<FilterRequest>>;

/// Takes requests for whoever reads the [`Inbox`]
#[derive(Clone, Debug)]
pub struct Requests {
    queue: Arc<Queue>,
    /// Holds one signal, sent after a request joined the queue
    wake: mpsc::Sender<()>,
}

/// Where the requests that [`Requests`] took arrive in order
#[derive(Debug)]
pub struct Inbox {
    queue: Arc<Queue>,
    wake: mpsc::Receiver<()>,
}

/// Both ends of a new queue
#[must_use]
pub fn requests() -> (Requests, Inbox) {
    let queue = Arc::<Queue>::default();
    let (wake, woken) = mpsc::channel(1);
    let inbox = Inbox {
        queue: Arc::clone(&queue),
        wake: woken,
    };
    (Requests { queue, wake }, inbox)
}

impl Requests {
    /// Queue `request` without waiting
    ///
    /// A value of the same drag as the newest request replaces it.
    ///
    /// # Errors
    ///
    /// Gives `request` back when the [`Inbox`] is gone.
    pub fn push(&self, request: FilterRequest) -> Result<(), FilterRequest> {
        if self.wake.is_closed() {
            return Err(request);
        }
        let mut queue = lock(&self.queue);
        match queue.back_mut() {
            Some(last) if last.is_replaced_by(&request) => *last = request,
            _ => queue.push_back(request),
        }
        drop(queue);
        // A signal that still waits covers this request too
        let _ = self.wake.try_send(());
        Ok(())
    }
}

impl Inbox {
    /// The next request; `None` once all came and every sender is gone
    pub async fn recv(&mut self) -> Option<FilterRequest> {
        loop {
            let next = lock(&self.queue).pop_front();
            if next.is_some() {
                return next;
            }
            self.wake.recv().await?;
        }
    }

    /// Every request that waits, at least one; `None` as for
    /// [`Inbox::recv`]
    pub(super) async fn recv_all(&mut self) -> Option<Vec<FilterRequest>> {
        let mut requests = vec![self.recv().await?];
        requests.extend(lock(&self.queue).drain(..));
        Some(requests)
    }
}

fn lock(queue: &Queue) -> MutexGuard<'_, VecDeque<FilterRequest>> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}
