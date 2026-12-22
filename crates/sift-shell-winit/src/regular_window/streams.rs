//! Subscriptions that wake the host only when a core channel changes
use std::hash::{Hash, Hasher};

use iced::futures::{Stream, stream};
use tokio::sync::watch;

pub(super) const SNAPSHOT_SUBSCRIPTION_ID: u64 = 1;
pub(super) const SHUTDOWN_SUBSCRIPTION_ID: u64 = 2;
pub(super) const PRICE_CHECK_SUBSCRIPTION_ID: u64 = 3;

/// A `watch` receiver identified by a fixed id, so iced keeps one
/// subscription per channel across view rebuilds
#[derive(Clone)]
pub(super) struct WatchSource<T> {
    pub(super) id: u64,
    pub(super) rx: watch::Receiver<T>,
}

impl<T> Hash for WatchSource<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// Yields every new value of a core channel, such as the app snapshot or
/// the newest price check; ends when the core drops the sender
pub(super) fn changes<T: Clone + Send + Sync + 'static>(
    source: &WatchSource<T>,
) -> impl Stream<Item = T> + use<T> {
    let rx = source.rx.clone();
    stream::unfold(rx, |mut rx| async move {
        rx.changed().await.ok()?;
        let value = rx.borrow_and_update().clone();
        Some((value, rx))
    })
}

/// Yields once when shutdown is signalled, then ends
pub(super) fn shutdown_stream(source: &WatchSource<bool>) -> impl Stream<Item = ()> + use<> {
    let rx = source.rx.clone();
    stream::unfold((rx, false), |(mut rx, done)| async move {
        if done {
            return None;
        }
        rx.wait_for(|&shutdown| shutdown).await.ok()?;
        Some(((), (rx, true)))
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use iced::futures::StreamExt;

    use super::*;

    #[test]
    fn shutdown_stream_emits_immediately_when_already_signaled() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("build test runtime");

        let (_shutdown_tx, shutdown_rx) = watch::channel(true);
        let mut stream = Box::pin(shutdown_stream(&WatchSource {
            id: SHUTDOWN_SUBSCRIPTION_ID,
            rx: shutdown_rx,
        }));

        runtime.block_on(async {
            let first = tokio::time::timeout(Duration::from_secs(1), stream.next())
                .await
                .expect("immediate shutdown message");
            assert_eq!(first, Some(()));

            let second = tokio::time::timeout(Duration::from_secs(1), stream.next())
                .await
                .expect("stream ends after shutdown");
            assert_eq!(second, None);
        });
    }

    #[test]
    fn changes_wake_the_host_only_for_new_values() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("build test runtime");

        let (tx, rx) = watch::channel(0_u32);
        let mut stream = Box::pin(changes(&WatchSource { id: 9, rx }));

        runtime.block_on(async {
            // Nothing changed: an idle host gets no message, however long it waits
            let idle = tokio::time::timeout(Duration::from_secs(3600), stream.next()).await;
            assert!(idle.is_err(), "no wakeup while nothing changes");

            tx.send_if_modified(|value| {
                let changed = *value != 0;
                *value = 0;
                changed
            });
            let unchanged = tokio::time::timeout(Duration::from_secs(60), stream.next()).await;
            assert!(unchanged.is_err(), "an unmodified send wakes nothing");

            tx.send_replace(1);
            tx.send_replace(2);
            let next = tokio::time::timeout(Duration::from_secs(1), stream.next()).await;
            assert_eq!(next.ok().flatten(), Some(2), "only the newest value");

            drop(tx);
            let end = tokio::time::timeout(Duration::from_secs(1), stream.next()).await;
            assert_eq!(end.ok().flatten(), None, "ends with the core");
        });
    }
}
