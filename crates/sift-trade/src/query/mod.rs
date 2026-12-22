//! Trade search query model
//!
//! A [`TradeQuery`] holds what a search asks for, with an enabled flag on
//! every part so the mod filter UI can toggle parts without rebuilding the
//! query. [`TradeQuery::build`] fills one from a parsed item and its matched
//! stats; [`TradeQuery::to_body`] renders the JSON the game's trade API
//! takes.

mod body;
mod build;
mod category;
mod stats;

use sift_game::Game;
use sift_item::ModSource;

pub use crate::query::{build::BuildOptions, stats::Tolerance};

/// A value with the flag that decides whether the search uses it
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Toggle<T> {
    pub value: T,
    pub enabled: bool,
}

impl<T> Toggle<T> {
    #[must_use]
    pub const fn on(value: T) -> Self {
        Self {
            value,
            enabled: true,
        }
    }

    #[must_use]
    pub const fn off(value: T) -> Self {
        Self {
            value,
            enabled: false,
        }
    }

    #[must_use]
    pub const fn with(value: T, enabled: bool) -> Self {
        Self { value, enabled }
    }
}

/// Inclusive bounds; a missing bound is open
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Range {
    #[must_use]
    pub const fn at_least(min: f64) -> Self {
        Self {
            min: Some(min),
            max: None,
        }
    }

    #[must_use]
    pub const fn exactly(value: f64) -> Self {
        Self {
            min: Some(value),
            max: Some(value),
        }
    }

    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }
}

/// Which listings a search returns
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum ListingStatus {
    /// Instant buyout or a seller online in this league
    #[default]
    Available,
    /// Instant buyout only
    Securable,
    /// Sellers online in any league
    Online,
    /// Sellers online in this league
    OnlineLeague,
    /// Everything, offline sellers included
    Any,
}

impl ListingStatus {
    /// The `query.status.option` value
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Securable => "securable",
            Self::Online => "online",
            Self::OnlineLeague => "onlineleague",
            Self::Any => "any",
        }
    }
}

/// The `type_filters.rarity` option
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum RarityFilter {
    Normal,
    Magic,
    Rare,
    Unique,
    /// `PoE1` foil uniques
    UniqueFoil,
    /// Normal, magic or rare
    NonUnique,
}

impl RarityFilter {
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Magic => "magic",
            Self::Rare => "rare",
            Self::Unique => "unique",
            Self::UniqueFoil => "uniquefoil",
            Self::NonUnique => "nonunique",
        }
    }
}

/// An item property or state filter
///
/// Each one maps to a filter group and key that depend on the game; see
/// [`TradeQuery::to_body`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ItemFilter {
    /// A trade category id such as `armour.chest`
    Category(&'static str),
    Rarity(RarityFilter),
    ItemLevel(Range),
    Quality(Range),
    GemLevel(Range),
    MapTier(Range),
    /// Largest linked socket group, `PoE1` only
    Links(Range),
    /// Socket count; rune sockets on `PoE2`
    Sockets(Range),
    Corrupted(bool),
    TwiceCorrupted(bool),
    Mirrored(bool),
    Identified(bool),
    Fractured(bool),
    /// `PoE2` only
    Sanctified(bool),
}

/// One stat condition of the search
#[derive(Clone, Debug, PartialEq)]
pub struct StatFilter {
    /// Trade stat id, such as `explicit.stat_3299347043`
    pub trade_id: String,
    /// The item's clipboard lines, or the pseudo stat's text
    pub text: String,
    pub source: ModSource,
    /// The item's value as the trade site compares it: the mean of the
    /// line's numbers, signed as the trade text shows them
    pub value: Option<f64>,
    /// Bounds sent to the API
    pub range: Range,
    pub enabled: bool,
}

/// Item lines the search ignores
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnmatchedStat {
    /// The clipboard lines
    pub text: String,
    /// How many of [`TradeQuery::stats`] come before these lines on the item
    pub position: usize,
}

/// A trade search for one game
#[derive(Clone, Debug, PartialEq)]
pub struct TradeQuery {
    pub game: Game,
    pub status: ListingStatus,
    /// Unique item name
    pub name: Option<Toggle<String>>,
    /// Base type, or the full name of items without a base line such as
    /// currency and gems
    pub base_type: Option<Toggle<String>>,
    pub filters: Vec<Toggle<ItemFilter>>,
    pub stats: Vec<StatFilter>,
    /// Item lines the stat matcher could not tie to one trade stat; the
    /// search ignores them, so the UI must show them
    pub unmatched: Vec<UnmatchedStat>,
}

impl TradeQuery {
    /// A query that matches every listing of `game`
    #[must_use]
    pub const fn new(game: Game) -> Self {
        Self {
            game,
            status: ListingStatus::Available,
            name: None,
            base_type: None,
            filters: Vec::new(),
            stats: Vec::new(),
            unmatched: Vec::new(),
        }
    }
}
