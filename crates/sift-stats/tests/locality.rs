//! Local weapon and armour stats resolve to the local trade ids of the
//! embedded bundles, and the same text on other classes to the global ids
#![cfg(test)]

use sift_game::Game;
use sift_stats::{Context, StatIndex};

/// Line, class that rolls it as a local stat, local id, class that rolls it
/// as a global stat, global id
type Case<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

const POE2: [Case<'_>; 8] = [
    (
        "15% increased Attack Speed",
        "Bows",
        "explicit.stat_210067635",
        "Gloves",
        "explicit.stat_681332047",
    ),
    (
        "+113 to Accuracy Rating",
        "Quarterstaves",
        "explicit.stat_691932474",
        "Rings",
        "explicit.stat_803737631",
    ),
    (
        "+70 to Armour",
        "Body Armours",
        "explicit.stat_3484657501",
        "Belts",
        "explicit.stat_809229260",
    ),
    (
        "+21 to Evasion Rating",
        "Boots",
        "explicit.stat_53045048",
        "Rings",
        "explicit.stat_2144192055",
    ),
    (
        "+40 to maximum Energy Shield",
        "Helmets",
        "explicit.stat_4052037485",
        "Amulets",
        "explicit.stat_3489782002",
    ),
    (
        "103% increased Armour",
        "Body Armours",
        "explicit.stat_1062208444",
        "Amulets",
        "explicit.stat_2866361420",
    ),
    (
        "80% increased Evasion Rating",
        "Helmets",
        "explicit.stat_124859000",
        "Rings",
        "explicit.stat_2106365538",
    ),
    (
        "12% reduced Attack Speed",
        "Crossbows",
        "explicit.stat_210067635",
        "Gloves",
        "explicit.stat_681332047",
    ),
];

const POE1: [Case<'_>; 5] = [
    (
        "15% increased Attack Speed",
        "Bows",
        "explicit.stat_210067635",
        "Gloves",
        "explicit.stat_681332047",
    ),
    (
        "+70 to Armour",
        "Body Armours",
        "explicit.stat_3484657501",
        "Belts",
        "explicit.stat_809229260",
    ),
    (
        "+21 to Evasion Rating",
        "Boots",
        "explicit.stat_53045048",
        "Rings",
        "explicit.stat_2144192055",
    ),
    (
        "+40 to maximum Energy Shield",
        "Helmets",
        "explicit.stat_4052037485",
        "Amulets",
        "explicit.stat_3489782002",
    ),
    (
        "+113 to Accuracy Rating",
        "Two Hand Swords",
        "explicit.stat_691932474",
        "Gloves",
        "explicit.stat_803737631",
    ),
];

fn assert_cases(game: Game, cases: &[Case<'_>]) {
    let index = StatIndex::baseline(game).unwrap();
    let trade_id = |line, class| {
        index
            .match_text(line, &Context::new(game).with_class(class))
            .map(|stat| stat.trade_id)
    };
    for (line, local_class, local, global_class, global) in cases {
        assert_eq!(
            trade_id(line, local_class),
            Ok(*local),
            "{line} on {local_class}"
        );
        assert_eq!(
            trade_id(line, global_class),
            Ok(*global),
            "{line} on {global_class}"
        );
    }
}

#[test]
fn poe2_local_lines_resolve_to_local_trade_ids() {
    assert_cases(Game::Poe2, &POE2);
}

#[test]
fn poe1_local_lines_resolve_to_local_trade_ids() {
    assert_cases(Game::Poe1, &POE1);
}
