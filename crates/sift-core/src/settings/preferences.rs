//! The choices in use, as services follow them

use std::{path::PathBuf, sync::Arc};

use sift_game::{Game, LeagueId};
use sift_store::{Currency, GameSettings, Hotkeys, OverlaySize, Position, Sellers};
use tokio::sync::watch;

use crate::{
    PerGame,
    settings::{Leagues, leagues},
};

/// The choices in use for both games
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preferences {
    games: PerGame<Arc<GamePreferences>>,
}

impl Preferences {
    #[must_use]
    pub const fn game(&self, game: Game) -> &Arc<GamePreferences> {
        self.games.get(game)
    }

    pub fn set_game(&mut self, game: Game, preferences: GamePreferences) {
        *self.games.get_mut(game) = Arc::new(preferences);
    }

    /// The default choices, for a service that nobody gave settings
    pub(crate) fn unchanging() -> watch::Receiver<Self> {
        watch::channel(Self::default()).1
    }
}

/// The choices in use for one game
#[derive(Clone, Debug, PartialEq)]
pub struct GamePreferences {
    /// The league to price in
    pub league: LeagueId,
    /// The user's league is no longer on the trade site; it stays chosen
    /// until the user picks another
    pub league_ended: bool,
    pub sellers: Sellers,
    pub currency: Currency,
    /// The loot filter; `None` until the user chooses one
    pub filter: Option<PathBuf>,
    /// What to register is in [`Hotkeys::bindings`]
    pub hotkeys: Hotkeys,
    pub size: OverlaySize,
    /// Where the user dragged the window to, which goes through
    /// [`keep_visible`](sift_platform_api::keep_visible) before use
    pub position: Option<Position>,
}

impl Default for GamePreferences {
    fn default() -> Self {
        Self::of(&GameSettings::default(), &Leagues::Loading)
    }
}

impl GamePreferences {
    /// The choices of the profile in use
    pub(super) fn of(settings: &GameSettings, known: &Leagues) -> Self {
        let profile = settings.active().cloned().unwrap_or_default();
        let (league, league_ended) = leagues::current(&profile.league, known);
        Self {
            league,
            league_ended,
            sellers: profile.sellers,
            currency: profile.currency,
            filter: profile.filter,
            hotkeys: profile.hotkeys,
            size: profile.size,
            position: settings.position,
        }
    }
}
