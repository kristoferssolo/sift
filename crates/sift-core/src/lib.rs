//! Layer 3 command and snapshot boundary between services and views, and
//! the services behind it
pub mod capture;
pub mod price_check;
pub mod pricing;

use sift_game::Game;
use tokio::sync::{mpsc, watch};

use crate::price_check::PriceCheckState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSnapshot {
    pub game: Game,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    SelectGame(Game),
}

#[derive(Clone)]
pub struct CoreHandle {
    pub commands: mpsc::Sender<Command>,
    pub snapshot: watch::Receiver<AppSnapshot>,
    /// The newest price check, published by a
    /// [`PriceChecker`](price_check::PriceChecker)
    pub price_check: watch::Receiver<PriceCheckState>,
}

pub struct CoreChannels {
    pub commands: mpsc::Receiver<Command>,
    pub snapshot: watch::Sender<AppSnapshot>,
    /// Clone this into a [`PriceChecker`](price_check::PriceChecker) before
    /// [`run`] takes the channels
    pub price_check: watch::Sender<PriceCheckState>,
}

#[must_use]
pub fn channels(game: Game) -> (CoreHandle, CoreChannels) {
    let (commands, receiver) = mpsc::channel(16);
    let (snapshot, updates) = watch::channel(AppSnapshot { game });
    let (price_check, price_checks) = watch::channel(PriceCheckState::Idle);
    (
        CoreHandle {
            commands,
            snapshot: updates,
            price_check: price_checks,
        },
        CoreChannels {
            commands: receiver,
            snapshot,
            price_check,
        },
    )
}

/// Processes commands and publishes deduplicated snapshots until all
/// [`CoreHandle`] senders are dropped
pub async fn run(mut channels: CoreChannels) {
    while let Some(command) = channels.commands.recv().await {
        match command {
            Command::SelectGame(game) => {
                channels.snapshot.send_if_modified(|snapshot| {
                    if snapshot.game == game {
                        false
                    } else {
                        snapshot.game = game;
                        true
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn run_deduplicates_snapshots_and_exits_when_handles_drop() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("build test runtime");

        runtime.block_on(async {
            let (mut handle, core_channels) = channels(Game::Poe1);
            let task = tokio::spawn(run(core_channels));

            assert_eq!(
                *handle.snapshot.borrow_and_update(),
                AppSnapshot { game: Game::Poe1 }
            );

            handle
                .commands
                .send(Command::SelectGame(Game::Poe2))
                .await
                .expect("send game switch");
            tokio::time::timeout(Duration::from_secs(1), handle.snapshot.changed())
                .await
                .expect("snapshot update within timeout")
                .expect("snapshot sender alive");
            assert_eq!(
                *handle.snapshot.borrow_and_update(),
                AppSnapshot { game: Game::Poe2 }
            );

            // Sending the active game again must not emit a redundant watch update
            handle
                .commands
                .send(Command::SelectGame(Game::Poe2))
                .await
                .expect("send duplicate game");
            tokio::task::yield_now().await;
            assert!(!handle.snapshot.has_changed().expect("watch sender alive"));

            drop(handle);
            tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .expect("core task exits within timeout")
                .expect("core task finishes cleanly");
        });
    }
}
