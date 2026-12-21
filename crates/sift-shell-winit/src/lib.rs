//! Layer 6 winit host on iced running on the application-owned Tokio runtime

pub mod executor;
#[cfg(feature = "perf-probe")]
mod perf_probe;

use std::hash::{Hash, Hasher};

use iced::{Element, Subscription, Task, Theme, futures::stream, window};
use sift_core::{AppSnapshot, CoreHandle};
use sift_shell::Shell;
use tokio::{runtime::Handle, sync::watch};

use crate::executor::{SharedTokioExecutor, install_runtime};
#[cfg(feature = "perf-probe")]
pub use crate::perf_probe::PerfProbe;

const SNAPSHOT_SUBSCRIPTION_ID: u64 = 1;
const SHUTDOWN_SUBSCRIPTION_ID: u64 = 2;

/// Decorated winit host that runs iced on the application-owned Tokio runtime
pub struct RegularWindow {
    core: CoreHandle,
    runtime: Handle,
    shutdown: watch::Receiver<bool>,
    open_window: bool,
}

impl RegularWindow {
    /// Creates a host that opens one decorated development window on startup
    #[must_use]
    pub const fn new(core: CoreHandle, runtime: Handle, shutdown: watch::Receiver<bool>) -> Self {
        Self {
            core,
            runtime,
            shutdown,
            open_window: true,
        }
    }

    /// Creates a zero-window daemon host that stays resident until shutdown
    #[must_use]
    pub const fn daemon(
        core: CoreHandle,
        runtime: Handle,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            core,
            runtime,
            shutdown,
            open_window: false,
        }
    }
}

struct WindowState {
    core: CoreHandle,
    snapshot: AppSnapshot,
    shutdown: watch::Receiver<bool>,
    exit_on_close: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Message {
    SnapshotChanged(AppSnapshot),
    WindowClosed,
    Shutdown,
    Ui,
}

#[derive(Clone)]
struct WatchSource<T> {
    id: u64,
    rx: watch::Receiver<T>,
}

impl<T> Hash for WatchSource<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

fn snapshot_stream(
    source: &WatchSource<AppSnapshot>,
) -> impl iced::futures::Stream<Item = Message> + use<> {
    let rx = source.rx.clone();
    stream::unfold(rx, |mut rx| async move {
        rx.changed().await.ok()?;
        let snapshot = *rx.borrow_and_update();
        Some((Message::SnapshotChanged(snapshot), rx))
    })
}

fn shutdown_stream(
    source: &WatchSource<bool>,
) -> impl iced::futures::Stream<Item = Message> + use<> {
    let rx = source.rx.clone();
    stream::unfold((rx, false), |(mut rx, done)| async move {
        if done {
            return None;
        }
        rx.wait_for(|&shutdown| shutdown).await.ok()?;
        Some((Message::Shutdown, (rx, true)))
    })
}

fn update(state: &mut WindowState, message: Message) -> Task<Message> {
    match message {
        Message::SnapshotChanged(snapshot) => {
            state.snapshot = snapshot;
            Task::none()
        }
        Message::WindowClosed if state.exit_on_close => iced::exit(),
        Message::WindowClosed | Message::Ui => Task::none(),
        Message::Shutdown => iced::exit(),
    }
}

fn view(state: &WindowState, _window: window::Id) -> Element<'_, Message> {
    sift_ui::view(&state.snapshot).map(|()| Message::Ui)
}

fn subscription(state: &WindowState) -> Subscription<Message> {
    let snapshots = Subscription::run_with(
        WatchSource {
            id: SNAPSHOT_SUBSCRIPTION_ID,
            rx: state.core.snapshot.clone(),
        },
        snapshot_stream,
    );
    let shutdown = Subscription::run_with(
        WatchSource {
            id: SHUTDOWN_SUBSCRIPTION_ID,
            rx: state.shutdown.clone(),
        },
        shutdown_stream,
    );
    let close = if state.exit_on_close {
        window::close_events().map(|_| Message::WindowClosed)
    } else {
        Subscription::none()
    };

    Subscription::batch([snapshots, shutdown, close])
}

impl Shell for RegularWindow {
    type Error = iced::Error;

    fn run(self) -> iced::Result {
        let Self {
            core,
            runtime,
            shutdown,
            open_window,
        } = self;

        let _scope = install_runtime(runtime);

        iced::daemon(
            move || {
                let mut core = core.clone();
                let snapshot = *core.snapshot.borrow_and_update();
                let state = WindowState {
                    core,
                    snapshot,
                    shutdown: shutdown.clone(),
                    exit_on_close: open_window,
                };
                let task = if open_window {
                    let (_id, open) = window::open(window::Settings::default());
                    open.discard()
                } else {
                    Task::none()
                };
                (state, task)
            },
            update,
            view,
        )
        .title("Sift")
        .theme(Theme::Dark)
        .subscription(subscription)
        .executor::<SharedTokioExecutor>()
        .run()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use iced::{
        Executor,
        futures::{SinkExt, StreamExt, channel::mpsc, future},
    };
    use sift_core::{Command, channels, run as run_core};
    use sift_game::Game;

    use super::*;

    #[test]
    fn core_snapshot_and_shutdown_streams_run_on_shared_executor() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("build shared runtime");

        let (mut core_handle, core_channels) = channels(Game::Poe1);
        let core_task = runtime.spawn(run_core(core_channels));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let initial_snapshot = *core_handle.snapshot.borrow_and_update();
        let mut state = WindowState {
            core: core_handle.clone(),
            snapshot: initial_snapshot,
            shutdown: shutdown_rx.clone(),
            exit_on_close: false,
        };

        let scope = install_runtime(runtime.handle().clone());
        let executor = SharedTokioExecutor::new().expect("create shared executor");

        let (tx, mut rx) = mpsc::channel(16);
        let (cancel_tx, mut cancel_rx) = iced::futures::channel::oneshot::channel::<()>();

        let mut snapshots = Box::pin(executor.enter(|| {
            snapshot_stream(&WatchSource {
                id: SNAPSHOT_SUBSCRIPTION_ID,
                rx: state.core.snapshot.clone(),
            })
        }));
        let mut shutdowns = Box::pin(executor.enter(|| {
            shutdown_stream(&WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: shutdown_rx,
            })
        }));

        let mut tx_snap = tx.clone();
        executor.spawn(async move {
            while let future::Either::Right((Some(message), _)) =
                future::select(&mut cancel_rx, snapshots.next()).await
            {
                let _ = tx_snap.send(message).await;
            }
        });

        let mut tx_shut = tx;
        executor.spawn(async move {
            while let Some(message) = shutdowns.next().await {
                let _ = tx_shut.send(message).await;
            }
        });

        runtime.block_on(async {
            core_handle
                .commands
                .send(Command::SelectGame(Game::Poe2))
                .await
                .expect("send game switch");

            let message = tokio::time::timeout(Duration::from_secs(1), rx.next())
                .await
                .expect("receive snapshot message within timeout")
                .expect("message stream open");
            assert_eq!(
                message,
                Message::SnapshotChanged(AppSnapshot { game: Game::Poe2 })
            );

            drop(update(&mut state, message));
            assert_eq!(state.snapshot.game, Game::Poe2);

            shutdown_tx.send(true).expect("send shutdown signal");
            let shutdown_msg = tokio::time::timeout(Duration::from_secs(1), rx.next())
                .await
                .expect("receive shutdown message within timeout")
                .expect("message stream open");
            assert_eq!(shutdown_msg, Message::Shutdown);
        });

        // Cancel subscription and drop UI handles, then verify core and Tokio exit cleanly
        drop(cancel_tx);
        drop(executor);
        drop(state);
        drop(core_handle);
        drop(scope);

        runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(1), core_task).await })
            .expect("core task exits within timeout")
            .expect("core task finishes cleanly");

        runtime.shutdown_timeout(Duration::from_secs(1));
    }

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
            assert_eq!(first, Some(Message::Shutdown));

            let second = tokio::time::timeout(Duration::from_secs(1), stream.next())
                .await
                .expect("stream ends after shutdown");
            assert_eq!(second, None);
        });
    }
}
