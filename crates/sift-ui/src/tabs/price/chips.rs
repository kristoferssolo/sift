//! The chips above the mod list: links or sockets, quality, item level and
//! base type, each a switch for that part of the search

use sift_trade::{ItemFilter, Range, TradeQuery};

use crate::tabs::price::text::number;

/// The part of the query a chip switches
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipFilter {
    /// The item filter at this index of the query
    Item(usize),
    Base,
}

/// One chip
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Chip {
    pub(super) filter: ChipFilter,
    pub(super) label: String,
    pub(super) on: bool,
}

/// The chips of `query` in the order they show
///
/// Linked sockets stand for the socket count. The base has no chip when the
/// search is for nothing else, as with currency and gems.
pub(super) fn chips(query: &TradeQuery) -> Vec<Chip> {
    let item = |label: fn(ItemFilter) -> Option<String>| {
        query
            .filters
            .iter()
            .enumerate()
            .find_map(|(index, filter)| {
                Some(Chip {
                    filter: ChipFilter::Item(index),
                    label: label(filter.value)?,
                    on: filter.enabled,
                })
            })
    };
    let base = query
        .base_type
        .as_ref()
        .filter(|_| query.base_is_optional())
        .map(|base| Chip {
            filter: ChipFilter::Base,
            label: base.value.clone(),
            on: base.enabled,
        });
    [
        item(links).or_else(|| item(sockets)),
        item(quality),
        item(item_level),
        base,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Switch the part of `query` behind `chip`
pub(super) fn toggle(query: &mut TradeQuery, chip: ChipFilter) {
    match chip {
        ChipFilter::Item(index) => {
            if let Some(filter) = query.filters.get_mut(index) {
                filter.enabled = !filter.enabled;
            }
        }
        ChipFilter::Base => {
            let on = query.base_type.as_ref().is_some_and(|base| base.enabled);
            query.set_base_enabled(!on);
        }
    }
}

fn links(filter: ItemFilter) -> Option<String> {
    match filter {
        ItemFilter::Links(range) => Some(format!("{} links", least(range)?)),
        _ => None,
    }
}

fn sockets(filter: ItemFilter) -> Option<String> {
    let ItemFilter::Sockets(range) = filter else {
        return None;
    };
    let count = least(range)?;
    let noun = if count == "1" { "socket" } else { "sockets" };
    Some(format!("{count} {noun}"))
}

fn quality(filter: ItemFilter) -> Option<String> {
    match filter {
        ItemFilter::Quality(range) => Some(format!("Quality {}%", least(range)?)),
        _ => None,
    }
}

fn item_level(filter: ItemFilter) -> Option<String> {
    match filter {
        ItemFilter::ItemLevel(range) => Some(format!("Item level {}", least(range)?)),
        _ => None,
    }
}

fn least(range: Range) -> Option<String> {
    range.min.map(number)
}

#[cfg(test)]
mod tests {
    use sift_core::price_check::GameData;
    use sift_game::Game;

    use super::*;

    const REGALIA: &str =
        include_str!("../../../../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt");
    const CUIRASS: &str = include_str!(
        "../../../../sift-item/tests/fixtures/poe2/ee2-armour-high-value-rare-item.txt"
    );
    const GEM: &str = include_str!("../../../../sift-item/tests/fixtures/poe1/vaal-skill-gem.txt");

    fn query(game: Game, text: &str) -> TradeQuery {
        let data = GameData::baseline(game).unwrap();
        data.prepare(text).unwrap().query
    }

    fn labels(query: &TradeQuery) -> Vec<(String, bool)> {
        let chips = chips(query).into_iter();
        chips.map(|chip| (chip.label, chip.on)).collect()
    }

    fn shown(labels: &[(&str, bool)]) -> Vec<(String, bool)> {
        let labels = labels.iter();
        labels.map(|(text, on)| ((*text).to_owned(), *on)).collect()
    }

    #[test]
    fn each_games_chips_follow_the_item() {
        assert_eq!(
            labels(&query(Game::Poe1, REGALIA)),
            shown(&[
                ("6 links", true),
                ("Quality 20%", false),
                ("Item level 86", false),
                ("Vaal Regalia", true),
            ])
        );
        assert_eq!(
            labels(&query(Game::Poe2, CUIRASS)),
            shown(&[
                ("3 sockets", false),
                ("Quality 20%", false),
                ("Item level 80", false),
                ("Soldier Cuirass", true),
            ])
        );
    }

    #[test]
    fn a_gem_keeps_its_name() {
        let gem = query(Game::Poe1, GEM);
        assert_eq!(labels(&gem), shown(&[("Quality 23%", true)]));
    }

    #[test]
    fn every_chip_changes_the_search_and_back() {
        for (game, text) in [(Game::Poe1, REGALIA), (Game::Poe2, CUIRASS)] {
            let start = query(game, text);
            for chip in chips(&start) {
                let mut edited = start.clone();
                toggle(&mut edited, chip.filter);
                assert_ne!(edited.to_body(), start.to_body(), "{}", chip.label);
                toggle(&mut edited, chip.filter);
                assert_eq!(edited, start, "{}", chip.label);
            }
        }
    }
}
