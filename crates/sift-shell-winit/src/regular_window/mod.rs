//! Regular desktop windows as the surfaces of the macOS development host

mod effects;
mod host;
#[cfg(feature = "perf-probe")]
mod perf_probe;
mod streams;
mod windows;

use sift_core::CoreHandle;
use sift_shell::Shell;
use tokio::{runtime::Handle, sync::watch};

#[cfg(feature = "perf-probe")]
pub use crate::regular_window::perf_probe::PerfProbe;
use crate::{
    executor::{SharedTokioExecutor, install_runtime},
    regular_window::host::Host,
};

/// Regular-window winit host that runs iced on the application-owned Tokio
/// runtime
pub struct RegularWindow {
    core: CoreHandle,
    runtime: Handle,
    shutdown: watch::Receiver<bool>,
    present: bool,
}

impl RegularWindow {
    /// Creates a host that opens the UI's surfaces as decorated development
    /// windows on startup
    #[must_use]
    pub const fn new(core: CoreHandle, runtime: Handle, shutdown: watch::Receiver<bool>) -> Self {
        Self {
            core,
            runtime,
            shutdown,
            present: true,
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
            present: false,
        }
    }
}

impl Shell for RegularWindow {
    type Error = iced::Error;

    fn run(self) -> iced::Result {
        let Self {
            core,
            runtime,
            shutdown,
            present,
        } = self;

        let _scope = install_runtime(runtime);

        // `SiftTheme` clears every window to transparent; views paint their
        // own backgrounds
        sift_ui::FONTS
            .into_iter()
            .fold(
                iced::daemon(
                    move || Host::boot(core.clone(), shutdown.clone(), present),
                    Host::update,
                    Host::view,
                ),
                iced::Daemon::font,
            )
            .title("Sift")
            .theme(Host::theme)
            .scale_factor(Host::scale_factor)
            .subscription(Host::subscription)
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
    use sift_core::{AppSnapshot, Command, channels, run as run_core};
    use sift_game::Game;

    use super::*;
    use crate::regular_window::{
        host::Message,
        streams::{
            SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID, WatchSource, changes,
            shutdown_stream,
        },
    };

    #[test]
    fn core_snapshot_and_shutdown_streams_run_on_shared_executor() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("build shared runtime");

        let (core_handle, core_channels) = channels(Game::Poe1);
        let core_task = runtime.spawn(run_core(core_channels));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let mut host = Host::new(core_handle.clone(), shutdown_rx.clone(), false);

        let scope = install_runtime(runtime.handle().clone());
        let executor = SharedTokioExecutor::new().expect("create shared executor");

        let (tx, mut rx) = mpsc::channel(16);
        let (cancel_tx, mut cancel_rx) = iced::futures::channel::oneshot::channel::<()>();

        let mut snapshots = Box::pin(executor.enter(|| {
            changes(&WatchSource {
                id: SNAPSHOT_SUBSCRIPTION_ID,
                rx: core_handle.snapshot.clone(),
            })
            .map(Message::SnapshotChanged)
        }));
        let mut shutdowns = Box::pin(executor.enter(|| {
            shutdown_stream(&WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: shutdown_rx,
            })
            .map(|()| Message::Shutdown)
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

            drop(host.update(message));
            assert_eq!(host.ui().theme().game(), Game::Poe2);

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
        drop(host);
        drop(core_handle);
        drop(scope);

        runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(1), core_task).await })
            .expect("core task exits within timeout")
            .expect("core task finishes cleanly");

        runtime.shutdown_timeout(Duration::from_secs(1));
    }
}
