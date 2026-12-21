//! Subscriptions that wake the host only when a core channel changes
use std::hash::{Hash, Hasher};

use iced::futures::{Stream, stream};
use sift_core::AppSnapshot;
use tokio::sync::watch;

pub(super) const SNAPSHOT_SUBSCRIPTION_ID: u64 = 1;
pub(super) const SHUTDOWN_SUBSCRIPTION_ID: u64 = 2;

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

/// Yields every new core snapshot
pub(super) fn snapshot_stream(
    source: &WatchSource<AppSnapshot>,
) -> impl Stream<Item = AppSnapshot> + use<> {
    let rx = source.rx.clone();
    stream::unfold(rx, |mut rx| async move {
        rx.changed().await.ok()?;
        let snapshot = *rx.borrow_and_update();
        Some((snapshot, rx))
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
}
