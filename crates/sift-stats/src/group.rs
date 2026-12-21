//! Trade stat groups and the item facts that choose between candidates

use sift_game::Game;
use sift_item::ModSource;

/// Trade search group, the part of a trade stat id before the dot
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Group {
    Explicit,
    Implicit,
    Enchant,
    Crafted,
    Fractured,
    Desecrated,
    /// `PoE2` runes and soul cores
    Rune,
    Scourge,
    Sanctum,
    Pseudo,
    /// A group this version does not know
    Other,
}

impl Group {
    /// Group of a trade stat id such as `explicit.stat_3299347043`
    #[must_use]
    pub fn of(trade_id: &str) -> Self {
        match trade_id
            .split_once('.')
            .map_or(trade_id, |(group, _)| group)
        {
            "explicit" => Self::Explicit,
            "implicit" => Self::Implicit,
            "enchant" => Self::Enchant,
            "crafted" => Self::Crafted,
            "fractured" => Self::Fractured,
            "desecrated" => Self::Desecrated,
            "rune" => Self::Rune,
            "scourge" => Self::Scourge,
            "sanctum" => Self::Sanctum,
            "pseudo" => Self::Pseudo,
            _ => Self::Other,
        }
    }

    /// Groups to search for a modifier source, most specific first
    ///
    /// Fractured and desecrated modifiers are also explicit modifiers, so
    /// the explicit group stands in when a stat has no group of its own.
    /// Corruption implicits sit in the `PoE1` implicit group and the `PoE2`
    /// enchant group.
    #[must_use]
    pub const fn for_source(source: ModSource, game: Game) -> &'static [Self] {
        match (source, game) {
            (ModSource::Implicit, _) | (ModSource::Corruption, Game::Poe1) => &[Self::Implicit],
            (ModSource::Corruption, Game::Poe2) => &[Self::Enchant, Self::Implicit],
            (ModSource::Enchant, _) => &[Self::Enchant],
            (ModSource::Crafted, _) => &[Self::Crafted],
            (ModSource::Fractured, _) => &[Self::Fractured, Self::Explicit],
            (ModSource::Desecrated, _) => &[Self::Desecrated, Self::Explicit],
            (ModSource::Rune, _) => &[Self::Rune],
            (ModSource::Scourge, _) => &[Self::Scourge],
            _ => &[Self::Explicit],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_come_from_the_id_prefix() {
        assert_eq!(Group::of("explicit.stat_3299347043"), Group::Explicit);
        assert_eq!(Group::of("rune.stat_1"), Group::Rune);
        assert_eq!(Group::of("veiled.stat_1"), Group::Other);
        assert_eq!(Group::of("no-dot"), Group::Other);
    }

    #[test]
    fn corruption_groups_differ_by_game() {
        assert_eq!(
            Group::for_source(ModSource::Corruption, Game::Poe1),
            [Group::Implicit]
        );
        assert_eq!(
            Group::for_source(ModSource::Corruption, Game::Poe2).first(),
            Some(&Group::Enchant)
        );
        assert_eq!(
            Group::for_source(ModSource::Fractured, Game::Poe2),
            [Group::Fractured, Group::Explicit]
        );
    }
}
