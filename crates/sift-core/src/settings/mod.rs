//! Settings: what the user chose, saved at once and followed by every
//! service
//!
//! [`SettingsService::serve`] owns `settings.toml`. Views send [`Request`]s
//! and draw the [`SettingsState`] that comes back on a `watch` channel. The
//! choices in use go out on a second one as [`Preferences`], which changes
//! only when a choice does: the price checker, the filter editor and the
//! economy audit follow it, and the platform layer reads the hotkeys to
//! register from it.
//!
//! A change shows at once and is written by one writer at a time. Changes
//! that come during a write share the next one, so the file always ends up
//! with the last value.

mod leagues;
mod preferences;
mod service;

use std::{path::PathBuf, sync::Arc};

use sift_game::Game;
use sift_platform_api::Chord;
use sift_pricing::League;
use tokio::sync::mpsc;

use crate::PerGame;

pub use crate::settings::{
    leagues::LeagueLists,
    preferences::{GamePreferences, Preferences},
    service::SettingsService,
};
pub use sift_pricing::LeagueChoice;
pub use sift_store::{
    Currency, HotkeyAction, HotkeyRefused, Hotkeys, NameRefused, OverlaySize, PROFILE_NAME_LIMIT,
    Position, Sellers,
};

/// Takes requests for the service without waiting or dropping any
///
/// The queue has no limit, as a lost change would leave the file without the
/// user's last choice. It stays small, because every request is one user
/// action and the service takes all that wait at once.
pub type Requests = mpsc::UnboundedSender<Request>;

/// Where the service reads them
pub type Inbox = mpsc::UnboundedReceiver<Request>;

/// Both ends of a new queue
#[must_use]
pub fn requests() -> (Requests, Inbox) {
    mpsc::unbounded_channel()
}

/// What the user or the platform layer asks of the service
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// The settings of this game show: look for its filter files and leagues
    /// again, and retry a save that failed
    Refresh(Game),
    /// Read a file again that could not be used
    Reload,
    /// Rename a damaged file and start with default settings
    StartOver,
    Change {
        game: Game,
        change: Change,
    },
    /// Other programs own the hotkeys of these actions
    HotkeysTaken {
        game: Game,
        actions: Vec<HotkeyAction>,
    },
}

/// One change to a game's settings; those of a profile go to the one in use
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    SelectProfile(String),
    /// Add a profile with the choices of the one in use, and use it
    NewProfile(String),
    /// One league by name, or whichever is current
    League(LeagueChoice),
    Sellers(Sellers),
    Currency(Currency),
    Filter(PathBuf),
    Hotkey(HotkeyAction, Chord),
    Size(OverlaySize),
    /// The user dragged the window here
    Move(Position),
}

/// Everything the settings tab shows
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsState {
    pub file: FileState,
    pub save: SaveState,
    games: PerGame<Arc<GameState>>,
}

impl SettingsState {
    #[must_use]
    pub const fn game(&self, game: Game) -> &Arc<GameState> {
        self.games.get(game)
    }

    /// Replace what shows for one game
    pub fn set_game(&mut self, game: Game, state: GameState) {
        *self.games.get_mut(game) = Arc::new(state);
    }
}

/// Whether the settings file could be read
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileState {
    #[default]
    Loading,
    Ready,
    /// The defaults are in use, and no change is taken or written
    Unusable(Unusable),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    /// Its content makes no sense; [`Request::StartOver`] renames it
    Damaged,
    /// A newer Sift wrote it
    Newer,
    /// The system refused to read it
    Refused,
}

/// Whether the file has every change
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SaveState {
    /// Nothing changed since the start
    #[default]
    Unchanged,
    Saving,
    Saved,
    /// The changes are in use but not in the file; the next change or
    /// [`Request::Refresh`] tries again
    Failed,
}

/// One game's settings as the tab shows them
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameState {
    pub profiles: Vec<ProfileEntry>,
    /// Name of the profile in use; `None` without profiles
    pub active: Option<String>,
    /// Its choices, or the defaults
    pub chosen: GamePreferences,
    /// What the user chose; the league it means now is in `chosen`
    pub league: LeagueChoice,
    pub leagues: Leagues,
    /// Name of the league that [`Self::current`] means now, once known
    pub current_league: Option<String>,
    pub filters: Filters,
    /// The chosen filter was not on the disk when Sift last looked
    pub filter_missing: bool,
    /// Actions whose hotkey another program owns
    pub taken: Vec<HotkeyAction>,
}

impl GameState {
    /// The choice that moves on to each new league, with the rules the user
    /// plays by
    #[must_use]
    pub fn current(&self) -> LeagueChoice {
        leagues::following(&self.league)
    }
}

/// One profile to choose
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEntry {
    pub name: String,
    /// The loot filter that opens with it
    pub filter: Option<PathBuf>,
}

/// The leagues to choose from
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Leagues {
    #[default]
    Loading,
    Listed(Arc<Vec<League>>),
    Failed,
}

/// The loot filters in the game's folder
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Filters {
    #[default]
    Loading,
    Listed(Arc<Vec<PathBuf>>),
    /// The game has no filter folder on this system
    NoFolder,
}
