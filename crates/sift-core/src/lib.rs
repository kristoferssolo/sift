//! Layer 3 command and snapshot boundary between services and views
use sift_game::Game;
use tokio::sync::{mpsc, watch};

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
}

pub struct CoreChannels {
    pub commands: mpsc::Receiver<Command>,
    pub snapshot: watch::Sender<AppSnapshot>,
}

#[must_use]
pub fn channels(game: Game) -> (CoreHandle, CoreChannels) {
    let (commands, receiver) = mpsc::channel(16);
    let (snapshot, updates) = watch::channel(AppSnapshot { game });
    (
        CoreHandle {
            commands,
            snapshot: updates,
        },
        CoreChannels {
            commands: receiver,
            snapshot,
        },
    )
}
