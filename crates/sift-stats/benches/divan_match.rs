//! Local wall-clock benchmarks for stat matching
//!
//! Budget: 8 modifiers under 25 µs ([ADR 0013](../../../docs/adr/0013-performance-budgets.md)).
//! The index is built once per game outside the measured loop.

use divan::{Bencher, black_box};
use sift_game::Game;
use sift_item::{Language, ModSource, Rarity, parse};
use sift_stats::{Context, StatIndex};

fn main() {
    divan::main();
}

/// Eight explicit lines of a rare body armour and a rare bow, with
/// advanced copy ranges
const LINES: [(Game, &str, [&str; 8]); 2] = [
    (
        Game::Poe1,
        "Body Armours",
        [
            "41(39-42)% increased Energy Shield",
            "+31(29-33) to maximum Energy Shield",
            "+22(20-25) to maximum Life",
            "+14(12-14)% to all Elemental Resistances",
            "+38(36-41)% to Lightning Resistance",
            "+19(16-20) to Intelligence",
            "14% increased Stun and Block Recovery",
            "-14% to Chaos Resistance",
        ],
    ),
    (
        Game::Poe2,
        "Bows",
        [
            "151(135-154)% increased Physical Damage",
            "Adds 47(47-59) to 92(74-97) Fire Damage",
            "15(14-16)% increased Attack Speed",
            "Leeches 9.6(9-9.9)% of Physical Damage as Life",
            "+113(98-123) to Accuracy Rating",
            "+3 to Level of all Attack Skills",
            "+4.4(3.81-4.4)% to Critical Hit Chance",
            "20(20-25)% chance to gain Onslaught on Killing Hits with this Weapon",
        ],
    ),
];

const ITEMS: [(&str, Game, &str); 2] = [
    (
        "poe1_rare_advanced",
        Game::Poe1,
        include_str!("../../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt"),
    ),
    (
        "poe2_rare_advanced",
        Game::Poe2,
        include_str!("../../sift-item/tests/fixtures/poe2/ee2-item-all-the-modifier-types.txt"),
    ),
];

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];

#[divan::bench(args = GAMES)]
fn match_8_lines(bencher: Bencher<'_, '_>, game: Game) {
    let (Ok(index), Some((_, class, lines))) = (
        StatIndex::baseline(game),
        LINES.iter().find(|(g, ..)| *g == game),
    ) else {
        return;
    };
    let rarity = Rarity::Rare;
    let context = Context::new(game)
        .with_source(ModSource::Explicit)
        .with_class(class)
        .with_rarity(&rarity);
    bencher.bench(|| {
        black_box(lines)
            .iter()
            .map(|line| index.match_line(line, &context).is_ok())
            .filter(|matched| *matched)
            .count()
    });
}

#[divan::bench(args = ["poe1_rare_advanced", "poe2_rare_advanced"])]
fn match_item(bencher: Bencher<'_, '_>, name: &str) {
    let Some((_, game, text)) = ITEMS.iter().find(|(label, ..)| *label == name) else {
        return;
    };
    let (Ok(index), Ok(item)) = (
        StatIndex::baseline(*game),
        parse(text, *game, Language::English),
    ) else {
        return;
    };
    bencher.bench(|| index.match_item(black_box(&item)));
}

#[divan::bench(args = GAMES, sample_count = 10)]
fn build_index(game: Game) -> bool {
    StatIndex::baseline(black_box(game)).is_ok()
}
