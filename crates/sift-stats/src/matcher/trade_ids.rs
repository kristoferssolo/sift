//! Trade ids for stats whose trade text other stats share
//!
//! The bundle joins trade stats to descriptions by text, so a description
//! can list two trade ids of one group, such as the local and global
//! `# to Spirit` of `PoE2`. These tables, derived from Awakened `PoE` Trade
//! (`PoE1`) and Exiled Exchange 2 (`PoE2`) data, name the trade stat number
//! of each such game stat; `data/README.md` describes the derivation.

use std::collections::HashMap;

use sift_game::Game;

use crate::matcher::index::Trade;

const POE1: &str = include_str!("../../data/poe1-trade-ids.tsv");
const POE2: &str = include_str!("../../data/poe2-trade-ids.tsv");

/// Game stat id to the trade stat numbers it owns
pub(super) fn table(game: Game) -> HashMap<&'static str, Vec<&'static str>> {
    let text = match game {
        Game::Poe1 => POE1,
        Game::Poe2 => POE2,
    };
    let mut table: HashMap<&str, Vec<&str>> = HashMap::new();
    for (stat, number) in text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
    {
        table.entry(stat).or_default().push(number);
    }
    table
}

/// Number of a trade stat id such as `explicit.stat_3299347043`
pub(super) fn number(trade_id: &str) -> Option<&str> {
    trade_id.rsplit_once("stat_").map(|(_, number)| number)
}

/// Within each group that lists several trade ids, keep the ids `owns`
/// accepts, unless it accepts none of them
pub(super) fn prune(trades: &mut Vec<Trade>, owns: impl Fn(&Trade) -> bool) {
    let groups: Vec<_> = trades.iter().map(|trade| trade.group).collect();
    for group in groups {
        let in_group = |trade: &Trade| trade.group == group;
        let count = trades.iter().filter(|t| in_group(t)).count();
        if count > 1 && trades.iter().any(|t| in_group(t) && owns(t)) {
            trades.retain(|t| !in_group(t) || owns(t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_parse_for_both_games() {
        assert_eq!(
            table(Game::Poe2).get("base_spirit").map(Vec::as_slice),
            Some(&["2704225257"][..])
        );
        assert!(table(Game::Poe1).len() > 50);
    }
}
