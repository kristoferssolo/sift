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

    /// Whether the search still finds items of this kind without its base
    /// type: by name, category or map tier
    #[must_use]
    pub fn base_is_optional(&self) -> bool {
        let narrows = |filter: &Toggle<ItemFilter>| {
            matches!(
                filter.value,
                ItemFilter::Category(_) | ItemFilter::MapTier(_)
            )
        };
        self.base_type.is_some() && (self.name.is_some() || self.filters.iter().any(narrows))
    }

    /// Search for the base type, or for any base of the item's category
    pub fn set_base_enabled(&mut self, enabled: bool) {
        let Some(base) = &mut self.base_type else {
            return;
        };
        base.enabled = enabled;
        // The category stands in for a base the search leaves open
        for filter in &mut self.filters {
            if let ItemFilter::Category(_) = filter.value {
                filter.enabled = !enabled;
            }
        }
    }

    /// Whether this search and `other` find the same listings
    ///
    /// Parts that are switched off in both do not count, so a bound of an
    /// unused stat makes no difference.
    #[must_use]
    pub fn same_search(&self, other: &Self) -> bool {
        self.game == other.game
            && self.status == other.status
            && used(self.name.as_ref()) == used(other.name.as_ref())
            && used(self.base_type.as_ref()) == used(other.base_type.as_ref())
            && self
                .filters
                .iter()
                .filter_map(|filter| used(Some(filter)))
                .eq(other.filters.iter().filter_map(|filter| used(Some(filter))))
            && self.used_stats().eq(other.used_stats())
    }

    fn used_stats(&self) -> impl Iterator<Item = (&str, Range)> {
        self.stats
            .iter()
            .filter(|stat| stat.enabled)
            .map(|stat| (stat.trade_id.as_str(), stat.range))
    }
}

/// The value of a part the search uses
fn used<T>(part: Option<&Toggle<T>>) -> Option<&T> {
    part.filter(|part| part.enabled).map(|part| &part.value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_category_stands_in_for_an_open_base() {
        let mut query = TradeQuery::new(Game::Poe1);
        query.base_type = Some(Toggle::on("Vaal Regalia".to_owned()));
        assert!(!query.base_is_optional(), "nothing else names the item");
        query.filters = vec![
            Toggle::off(ItemFilter::Category("armour.chest")),
            Toggle::on(ItemFilter::Corrupted(false)),
        ];
        assert!(query.base_is_optional());
        query.set_base_enabled(false);
        assert!(query.base_type.as_ref().is_some_and(|base| !base.enabled));
        assert!(query.filters.iter().all(|filter| filter.enabled));
        query.set_base_enabled(true);
        assert!(!query.filters[0].enabled);
    }

    #[test]
    fn only_parts_in_use_tell_searches_apart() {
        let mut query = TradeQuery::new(Game::Poe2);
        query.base_type = Some(Toggle::on("Soldier Cuirass".to_owned()));
        query.filters = vec![Toggle::off(ItemFilter::ItemLevel(Range::at_least(80.0)))];
        query.stats = vec![StatFilter {
            trade_id: "explicit.stat_3299347043".to_owned(),
            text: "+42 to maximum Life".to_owned(),
            source: ModSource::Explicit,
            value: Some(42.0),
            range: Range::at_least(37.0),
            enabled: false,
        }];
        let edited = |edit: fn(&mut TradeQuery)| {
            let mut other = query.clone();
            edit(&mut other);
            query.same_search(&other)
        };
        assert!(edited(|_| {}));
        assert!(edited(|other| other.stats[0].range.min = Some(40.0)));
        assert!(!edited(|other| other.stats[0].enabled = true));
        assert!(!edited(|other| other.filters[0].enabled = true));
        assert!(!edited(|other| other.set_base_enabled(false)));
        assert!(!edited(|other| other.status = ListingStatus::Any));

        query.stats[0].enabled = true;
        let mut other = query.clone();
        other.stats[0].range.max = Some(50.0);
        assert!(!query.same_search(&other));
    }
}
