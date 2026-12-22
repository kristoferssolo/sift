use std::fmt;

use serde::{Deserialize, Serialize};
use sift_game::Game;

/// Kind of item a search is built for
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// `PoE1` only
    Maps,
    /// `PoE2` only
    Waystones,
    /// Flasks of both games, and the charms of `PoE2`
    Flasks,
    /// Free text for any item, without a modifier pool
    Custom,
}

impl Tool {
    /// Every tool, in display order
    pub const ALL: [Self; 4] = [Self::Maps, Self::Waystones, Self::Flasks, Self::Custom];

    #[must_use]
    pub const fn supports(self, game: Game) -> bool {
        match self {
            Self::Maps => matches!(game, Game::Poe1),
            Self::Waystones => matches!(game, Game::Poe2),
            Self::Flasks | Self::Custom => true,
        }
    }

    /// Name of the tool's pool in `sift-data`
    pub(crate) const fn pool(self) -> Option<&'static str> {
        match self {
            Self::Maps => Some("maps"),
            Self::Waystones => Some("waystones"),
            Self::Flasks => Some("flasks"),
            Self::Custom => None,
        }
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.pool().unwrap_or("custom"))
    }
}
