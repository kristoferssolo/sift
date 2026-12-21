//! Known block keywords, conditions and actions, per game
//!
//! The lists follow the public item filter reference at
//! `pathofexile.com/item-filter/about`. It shows one list for both games and
//! labels four conditions `PoE2`-only; every other entry counts as shared.

use sift_game::Game;

/// What a block does with the items it matches
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Visibility {
    Show,
    Hide,
    /// Minimum-size label; the reference allows it in Ruthless filters only
    Minimal,
}

impl Visibility {
    const ALL: [Self; 3] = [Self::Show, Self::Hide, Self::Minimal];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Show => "Show",
            Self::Hide => "Hide",
            Self::Minimal => "Minimal",
        }
    }

    /// Keywords match ASCII case-insensitively
    pub(crate) fn from_keyword(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|v| v.name().eq_ignore_ascii_case(word))
    }
}

/// The values a condition takes after its operator
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueKind {
    /// Whole numbers, such as `ItemLevel >= 75`
    Number,
    /// `True` or `False`
    Boolean,
    /// Names matched as substrings, or exactly with `==`
    Names,
    /// An optional count, then names: `HasExplicitMod >=2 "of Haast" "of Ephij"`
    CountedNames,
    /// `Normal`, `Magic`, `Rare` or `Unique`, ordered for comparisons
    Rarity,
    /// Influence names or `None`
    Influence,
    /// A count, colour letters or both: `Sockets >= 5GGG`
    Sockets,
    /// `True`, `False` or gem names
    BooleanOrNames,
}

macro_rules! conditions {
    ($($variant:ident: $value:ident $(, $only:ident)?;)*) => {
        /// A condition keyword the reference lists
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Condition {
            $($variant,)*
        }

        impl Condition {
            /// Every known condition, in reference order
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// Keyword as the reference spells it
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)*
                }
            }

            #[must_use]
            pub const fn value_kind(self) -> ValueKind {
                match self {
                    $(Self::$variant => ValueKind::$value,)*
                }
            }

            /// Whether the game knows this condition
            #[must_use]
            pub const fn exists_in(self, game: Game) -> bool {
                match self {
                    $(Self::$variant => conditions!(@game game $($only)?),)*
                }
            }
        }
    };
    (@game $game:ident) => { true };
    (@game $game:ident $only:ident) => { matches!($game, Game::$only) };
}

conditions! {
    AlternateQuality: Boolean;
    AlwaysShow: Boolean, Poe2;
    AnyEnchantment: Boolean;
    ArchnemesisMod: Names;
    AreaLevel: Number;
    BaseArmour: Number;
    BaseDefencePercentile: Number;
    BaseEnergyShield: Number;
    BaseEvasion: Number;
    BaseType: Names;
    BaseWard: Number;
    BlightedMap: Boolean;
    Class: Names;
    Corrupted: Boolean;
    CorruptedMods: Number;
    DropLevel: Number;
    ElderItem: Boolean;
    ElderMap: Boolean;
    EnchantmentPassiveNode: Names;
    EnchantmentPassiveNum: Number;
    Exceptional: Boolean;
    Fated: Boolean;
    Foulborn: Boolean;
    FracturedItem: Boolean;
    GemLevel: Number;
    HasCruciblePassiveTree: Boolean;
    HasEaterOfWorldsImplicit: Number;
    HasEnchantment: CountedNames;
    HasExplicitMod: CountedNames;
    HasImplicitMod: Boolean;
    HasInfluence: Influence;
    HasSearingExarchImplicit: Number;
    HasVaalUniqueMod: Boolean, Poe2;
    Height: Number;
    Identified: Boolean;
    Imbued: Boolean;
    IsVaalUnique: Boolean, Poe2;
    ItemLevel: Number;
    LinkedSockets: Number;
    MapTier: Number;
    MemoryStrands: Number;
    MirageMap: Boolean;
    Mirrored: Boolean;
    Quality: Number;
    Rarity: Rarity;
    Replica: Boolean;
    Scourged: Boolean;
    ShapedMap: Boolean;
    ShaperItem: Boolean;
    SocketGroup: Sockets;
    Sockets: Sockets;
    StackSize: Number;
    SynthesisedItem: Boolean;
    TransfiguredGem: BooleanOrNames;
    TwiceCorrupted: Boolean;
    UberBlightedMap: Boolean;
    UnidentifiedItemTier: Number;
    Vestigial: Boolean;
    WaystoneTier: Number, Poe2;
    Width: Number;
    ZanaMemory: Boolean;
}

macro_rules! actions {
    ($($variant:ident: $min:literal..=$max:literal;)*) => {
        /// An action keyword the reference lists, plus `Continue`
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Action {
            $($variant,)*
        }

        impl Action {
            /// Every known action, in reference order
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)*
                }
            }

            /// Fewest and most arguments the action takes
            pub(crate) const fn arity(self) -> (usize, usize) {
                match self {
                    $(Self::$variant => ($min, $max),)*
                }
            }
        }
    };
}

actions! {
    PlayAlertSound: 1..=2;
    PlayAlertSoundPositional: 1..=2;
    CustomAlertSound: 1..=2;
    CustomAlertSoundOptional: 1..=2;
    DisableDropSound: 0..=0;
    EnableDropSound: 0..=0;
    DisableDropSoundIfAlertSound: 0..=0;
    EnableDropSoundIfAlertSound: 0..=0;
    MinimapIcon: 1..=3;
    PlayEffect: 1..=2;
    SetBackgroundColor: 3..=4;
    SetBorderColor: 3..=4;
    SetFontSize: 1..=1;
    SetTextColor: 3..=4;
    Continue: 0..=0;
}

impl Action {
    /// Whether the game knows this action; the reference lists no
    /// game-specific actions
    #[must_use]
    pub const fn exists_in(self, _game: Game) -> bool {
        true
    }
}

/// The keyword that starts a line inside a block
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Keyword {
    Condition(Condition),
    Action(Action),
    /// A word neither list knows, or a keyword of the other game
    Unknown,
}

impl Keyword {
    /// Look a keyword up for one game, ASCII case-insensitively
    ///
    /// The reference does not say whether keywords are case-sensitive; Sift
    /// accepts any case and keeps the original spelling in the document.
    #[must_use]
    pub fn lookup(word: &str, game: Game) -> Self {
        let condition = Condition::ALL
            .iter()
            .find(|c| c.name().eq_ignore_ascii_case(word))
            .filter(|c| c.exists_in(game));
        if let Some(condition) = condition {
            return Self::Condition(*condition);
        }
        Action::ALL
            .iter()
            .find(|a| a.name().eq_ignore_ascii_case(word))
            .filter(|a| a.exists_in(game))
            .map_or(Self::Unknown, |action| Self::Action(*action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_is_case_insensitive_and_per_game() {
        assert_eq!(
            Keyword::lookup("itemlevel", Game::Poe1),
            Keyword::Condition(Condition::ItemLevel)
        );
        assert_eq!(
            Keyword::lookup("WaystoneTier", Game::Poe2),
            Keyword::Condition(Condition::WaystoneTier)
        );
        assert_eq!(
            Keyword::lookup("WaystoneTier", Game::Poe1),
            Keyword::Unknown
        );
        assert_eq!(
            Keyword::lookup("Continue", Game::Poe1),
            Keyword::Action(Action::Continue)
        );
        assert_eq!(Keyword::lookup("Prophecy", Game::Poe1), Keyword::Unknown);
    }

    #[test]
    fn reference_lists_are_complete() {
        assert_eq!(Condition::ALL.len(), 61);
        assert_eq!(Action::ALL.len(), 15);
        assert_eq!(Condition::SocketGroup.name(), "SocketGroup");
    }
}
