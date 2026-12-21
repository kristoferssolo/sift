use sift_game::Game;

use crate::{Labels, canonical_u32};

/// A state line such as `Corrupted` or `Shaper Item`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Flag {
    Corrupted,
    TwiceCorrupted,
    Mirrored,
    Split,
    Unidentified,
    /// `Unidentified (Tier 4)`
    UnidentifiedTier(u32),
    Unmodifiable,
    /// `PoE2` only; `Sanctified Staff` is a base, so only the exact line counts
    Sanctified,
    /// `Fractured Item`
    Fractured,
    /// `Synthesised Item`, `PoE1` only
    Synthesised,
    /// `Foil Unique`, `PoE1` only
    Foil,
    /// `PoE1` only
    Influence(Influence),
}

/// `PoE1` influence named by an `<Influence> Item` line
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Influence {
    Shaper,
    Elder,
    Crusader,
    Redeemer,
    Hunter,
    Warlord,
    SearingExarch,
    EaterOfWorlds,
}

impl Flag {
    /// Whether the game prints this flag at all
    #[must_use]
    pub const fn exists_in(self, game: Game) -> bool {
        match self {
            Self::Sanctified => matches!(game, Game::Poe2),
            Self::Synthesised | Self::Foil | Self::Split | Self::Influence(_) => {
                matches!(game, Game::Poe1)
            }
            _ => true,
        }
    }

    /// Whether the flag marks an item that cannot be modified further
    #[must_use]
    pub const fn is_corruption(self) -> bool {
        matches!(self, Self::Corrupted | Self::TwiceCorrupted)
    }

    pub(crate) fn parse(line: &str, game: Game, labels: &Labels) -> Option<Self> {
        let (open, close) = labels.unidentified_tier;
        let flag = labels
            .flags
            .iter()
            .find_map(|(text, flag)| (*text == line).then_some(*flag))
            .or_else(|| {
                line.strip_prefix(open)
                    .and_then(|rest| rest.strip_suffix(close))
                    .and_then(canonical_u32)
                    .map(Self::UnidentifiedTier)
            })?;
        flag.exists_in(game).then_some(flag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::Language;

    fn parse(line: &str, game: Game) -> Option<Flag> {
        Flag::parse(line, game, Language::English.labels())
    }

    #[test]
    fn game_specific_flags_only_parse_for_their_game() {
        assert_eq!(parse("Sanctified", Game::Poe2), Some(Flag::Sanctified));
        assert_eq!(parse("Sanctified", Game::Poe1), None);
        assert_eq!(
            parse("Shaper Item", Game::Poe1),
            Some(Flag::Influence(Influence::Shaper))
        );
        assert_eq!(parse("Shaper Item", Game::Poe2), None);
    }

    #[test]
    fn unidentified_tier_needs_a_canonical_number() {
        assert_eq!(
            parse("Unidentified (Tier 4)", Game::Poe2),
            Some(Flag::UnidentifiedTier(4))
        );
        assert_eq!(parse("Unidentified (Tier 04)", Game::Poe2), None);
        assert_eq!(parse("Unidentified (Tier +4)", Game::Poe2), None);
        assert_eq!(parse("Corrupted ", Game::Poe1), None);
    }
}
