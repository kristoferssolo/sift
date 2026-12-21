//! Match modifier lines to trade stat ids for Path of Exile 1 and 2
//!
//! A [`StatIndex`] is built once per game from the embedded `sift-data`
//! bundle. Matching turns every number of a line into `#`, looks the key up
//! in a hash map built from the game's stat description templates, and
//! picks one trade stat with the modifier source, the affix name of an
//! advanced copy, the item rarity (affix or unique modifiers), the item
//! class (local or global stats) and the value conditions of each template. A line that still fits several trade stats,
//! or none, is reported as [`Unmatched`] rather than guessed.
//!
//! ```
//! use sift_game::Game;
//! use sift_item::ModSource;
//! use sift_stats::{Context, StatIndex, Unmatched};
//!
//! let index = StatIndex::baseline(Game::Poe1)?;
//! let gloves = Context::new(Game::Poe1).with_class("Gloves");
//! let stat = index.match_line("+42(40-49) to maximum Life", &gloves);
//! assert_eq!(stat.as_ref().map(|s| s.trade_id), Ok("explicit.stat_3299347043"));
//! assert_eq!(stat.map(|s| s.rolls[0].max), Ok(Some(49.0)));
//!
//! let crafted = gloves.with_source(ModSource::Crafted);
//! let stat = index.match_line("12% reduced Attack Speed", &crafted);
//! assert_eq!(stat.map(|s| s.rolls[0].value), Ok(-12.0));
//! assert_eq!(
//!     index.match_line("Grants a wish", &gloves),
//!     Err(Unmatched::Unknown)
//! );
//! # Ok::<(), sift_data::Error>(())
//! ```

mod group;
mod matcher;

use sift_game::Game;
use sift_item::{ModSource, Rarity};

pub use crate::{
    group::Group,
    matcher::{ItemStat, StatIndex, StatMatch, Unmatched},
};

/// What the matcher knows about a line besides its text
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context<'a> {
    pub game: Game,
    pub source: ModSource,
    /// Item class as the clipboard prints it, such as `Body Armours`
    pub class: Option<&'a str>,
    /// Affix name from an advanced copy header, such as `Seraphim's`
    pub name: Option<&'a str>,
    /// Item rarity; explicit lines of unique items come from unique
    /// modifiers, those of magic and rare items from prefixes and suffixes
    pub rarity: Option<&'a Rarity>,
}

impl<'a> Context<'a> {
    /// An explicit modifier on an item of unknown class
    #[must_use]
    pub const fn new(game: Game) -> Self {
        Self {
            game,
            source: ModSource::Explicit,
            class: None,
            name: None,
            rarity: None,
        }
    }

    #[must_use]
    pub const fn with_source(self, source: ModSource) -> Self {
        Self { source, ..self }
    }

    #[must_use]
    pub const fn with_class(self, class: &'a str) -> Self {
        Self {
            class: Some(class),
            ..self
        }
    }

    #[must_use]
    pub const fn with_rarity(self, rarity: &'a Rarity) -> Self {
        Self {
            rarity: Some(rarity),
            ..self
        }
    }

    #[must_use]
    pub const fn with_name(self, name: &'a str) -> Self {
        Self {
            name: Some(name),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffixes_set_the_source() {
        let Ok(index) = StatIndex::baseline(Game::Poe1) else {
            panic!("embedded baseline");
        };
        let context = Context::new(Game::Poe1).with_class("Rings");
        let crafted = index.match_text("+20 to maximum Life (crafted)", &context);
        assert_eq!(crafted.map(|s| s.trade_id), Ok("crafted.stat_3299347043"));
        let implicit = index.match_text("+20 to maximum Life (implicit)", &context);
        assert_eq!(implicit.map(|s| s.trade_id), Ok("implicit.stat_3299347043"));
    }

    #[test]
    fn the_other_game_is_refused() {
        let Ok(index) = StatIndex::baseline(Game::Poe2) else {
            panic!("embedded baseline");
        };
        assert_eq!(
            index.match_line("+20 to maximum Life", &Context::new(Game::Poe1)),
            Err(Unmatched::WrongGame)
        );
    }
}
