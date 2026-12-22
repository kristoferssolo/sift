//! Building a query from a parsed item and its matched stats

use sift_game::Game;
use sift_item::{Flag, Item, Language, Rarity, Socket};
use sift_stats::ItemStat;

use crate::{
    error::BuildError,
    query::{
        ItemFilter, ListingStatus, Range, RarityFilter, Toggle, TradeQuery, UnmatchedStat,
        category,
        stats::{Matched, Tolerance, influence_filter},
    },
};

/// Choices a query build takes besides the item
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BuildOptions {
    pub status: ListingStatus,
    pub tolerance: Tolerance,
}

/// What kind of listing the item prices as
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    /// Normal, magic or rare equipment, jewels, flasks and the like
    Crafted(Rarity3),
    /// Maps and waystones, priced by tier
    Map(Rarity3),
    Unique,
    Gem,
    /// Currency, cards and anything priced by name alone
    Named,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Rarity3 {
    Normal,
    Magic,
    Rare,
}

impl Kind {
    fn of(item: &Item) -> Self {
        let crafted = |rarity| match item.map_tier() {
            Some(_) => Self::Map(rarity),
            None => Self::Crafted(rarity),
        };
        match item.rarity() {
            Some(Rarity::Normal) => crafted(Rarity3::Normal),
            Some(Rarity::Magic) => crafted(Rarity3::Magic),
            Some(Rarity::Rare) => crafted(Rarity3::Rare),
            Some(Rarity::Unique) => Self::Unique,
            Some(Rarity::Gem) => Self::Gem,
            _ => Self::Named,
        }
    }
}

impl TradeQuery {
    /// Build a search for listings like `item`
    ///
    /// `stats` are the item's matched stats, as
    /// [`sift_stats::StatIndex::match_item`] returns them. Every part of the
    /// query gets an enabled flag; the defaults price the item the way a
    /// player would search for it by hand.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::WrongGame`] when the item was parsed for the
    /// other game.
    pub fn build(
        game: Game,
        item: &Item,
        stats: &[ItemStat<'_>],
        options: &BuildOptions,
    ) -> Result<Self, BuildError> {
        if item.game() != game {
            return Err(BuildError::WrongGame {
                query: game,
                item: item.game(),
            });
        }
        let kind = Kind::of(item);
        let mut query = Self::new(game);
        query.status = options.status;
        (query.name, query.base_type) = names(game, item, kind);
        query.filters = filters(game, item, kind, query.base_type.is_none());
        let mut matched: Vec<Matched<'_>> = Vec::new();
        for stat in stats {
            match &stat.outcome {
                Ok(found) => Matched::add(&mut matched, found.trade_id, stat, &found.rolls),
                Err(_) => query.unmatched.push(UnmatchedStat {
                    text: stat.text.clone(),
                    position: matched.len(),
                }),
            }
        }
        // Uniques price by name and maps by tier
        let priced_by_stats = !matches!(kind, Kind::Unique | Kind::Map(_));
        query.stats = matched
            .into_iter()
            .map(|stat| stat.filter(priced_by_stats, options.tolerance))
            .collect();
        query
            .stats
            .extend(item.influences().filter_map(influence_filter));
        Ok(query)
    }
}

type Names = (Option<Toggle<String>>, Option<Toggle<String>>);

/// Unique name and base type
fn names(game: Game, item: &Item, kind: Kind) -> Names {
    let name = || Some(Toggle::on(item.name().to_owned()));
    let base = item.base().map(|base| Toggle::on(base.to_owned()));
    let identified = !item.is_unidentified();
    match kind {
        // An unidentified unique shows only its base
        Kind::Unique if identified && base.is_some() => (name(), base),
        Kind::Unique | Kind::Gem | Kind::Named => (None, name()),
        Kind::Crafted(rarity) | Kind::Map(rarity) => {
            let base_type = match rarity {
                Rarity3::Normal => Some(Toggle::on(normal_base(item))),
                _ if base.is_some() => base,
                // Unidentified magic and rare items show only their base
                _ if !identified => name(),
                // Magic names wrap the base in affix names; the category
                // stands in for it
                _ => None,
            };
            // PoE1 map bases on the trade site carry no tier; PoE2 waystone
            // bases do
            let base_type = match (game, kind) {
                (Game::Poe1, Kind::Map(_)) => base_type.map(|base| Toggle {
                    value: without_tier(item, &base.value).to_owned(),
                    ..base
                }),
                _ => base_type,
            };
            (None, base_type)
        }
    }
}

/// `Strand Map (Tier 16)` without its tier suffix
fn without_tier<'a>(item: &Item, name: &'a str) -> &'a str {
    match item.language() {
        Language::English => name
            .strip_suffix(')')
            .and_then(|rest| rest.rsplit_once(" (Tier "))
            .filter(|(_, tier)| !tier.is_empty() && tier.bytes().all(|b| b.is_ascii_digit()))
            .map_or(name, |(base, _)| base),
        _ => name,
    }
}

/// Base of a normal item: its name without the quality prefix
fn normal_base(item: &Item) -> String {
    let name = item.name();
    match item.language() {
        Language::English => name.strip_prefix("Superior ").unwrap_or(name).to_owned(),
        _ => name.to_owned(),
    }
}

fn filters(game: Game, item: &Item, kind: Kind, no_base: bool) -> Vec<Toggle<ItemFilter>> {
    let mut filters = Vec::new();
    if let Kind::Crafted(rarity) = kind {
        if let Some(id) = item.class().and_then(|class| category::of(game, class)) {
            filters.push(Toggle::with(ItemFilter::Category(id), no_base));
        }
        filters.push(Toggle::on(ItemFilter::Rarity(RarityFilter::NonUnique)));
        if let Some(level) = item.item_level() {
            let enabled = rarity != Rarity3::Rare;
            filters.push(Toggle::with(
                ItemFilter::ItemLevel(Range::at_least(f64::from(level))),
                enabled,
            ));
        }
    }
    if kind == Kind::Unique {
        let foil = item.flags().any(|flag| flag == Flag::Foil);
        let rarity = if foil {
            RarityFilter::UniqueFoil
        } else {
            RarityFilter::Unique
        };
        filters.push(Toggle::on(ItemFilter::Rarity(rarity)));
    }
    if let Some(tier) = item.map_tier() {
        filters.push(Toggle::on(ItemFilter::MapTier(Range::exactly(f64::from(
            tier,
        )))));
    }
    if kind == Kind::Gem
        && let Some(level) = item.gem_level()
    {
        filters.push(Toggle::on(ItemFilter::GemLevel(Range::at_least(
            f64::from(level),
        ))));
    }
    if let Some(quality) = item.quality().filter(|quality| *quality > 0) {
        filters.push(Toggle::with(
            ItemFilter::Quality(Range::at_least(f64::from(quality))),
            kind == Kind::Gem,
        ));
    }
    sockets(game, item, &mut filters);
    if kind != Kind::Named {
        states(game, item, &mut filters);
    }
    filters
}

fn sockets(game: Game, item: &Item, filters: &mut Vec<Toggle<ItemFilter>>) {
    let Some(sockets) = item.sockets() else {
        return;
    };
    let count = |n: usize| u32::try_from(n).map_or_else(|_| f64::from(u32::MAX), f64::from);
    match game {
        Game::Poe1 => {
            let links = sockets.max_links();
            if links >= 2 {
                filters.push(Toggle::with(
                    ItemFilter::Links(Range::at_least(count(links))),
                    links >= 5,
                ));
            }
            filters.push(Toggle::off(ItemFilter::Sockets(Range::at_least(count(
                sockets.count(),
            )))));
        }
        Game::Poe2 => {
            let runes = sockets
                .groups()
                .iter()
                .flatten()
                .filter(|socket| **socket == Socket::Rune)
                .count();
            if runes > 0 {
                filters.push(Toggle::off(ItemFilter::Sockets(Range::at_least(count(
                    runes,
                )))));
            }
        }
    }
}

/// Corruption, identification and the other state flags
fn states(game: Game, item: &Item, filters: &mut Vec<Toggle<ItemFilter>>) {
    filters.push(Toggle::on(ItemFilter::Corrupted(item.is_corrupted())));
    for flag in item.flags() {
        let filter = match flag {
            Flag::TwiceCorrupted => ItemFilter::TwiceCorrupted(true),
            Flag::Mirrored => ItemFilter::Mirrored(true),
            Flag::Unidentified | Flag::UnidentifiedTier(_) => ItemFilter::Identified(false),
            Flag::Fractured => ItemFilter::Fractured(true),
            Flag::Sanctified if game == Game::Poe2 => ItemFilter::Sanctified(true),
            _ => continue,
        };
        let toggle = Toggle::on(filter);
        if !filters.contains(&toggle) {
            filters.push(toggle);
        }
    }
}
