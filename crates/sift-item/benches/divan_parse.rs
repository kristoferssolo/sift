//! Local wall-clock benchmarks for item parsing and serialization
//!
//! Budget: under 5 µs p50 per item ([ADR 0013](../../../docs/adr/0013-performance-budgets.md))

use divan::{Bencher, black_box};
use sift_game::Game;
use sift_item::{Item, Language, ParseError, parse};

fn main() {
    divan::main();
}

/// Representative items, from small to the largest in the corpus
const ITEMS: [(&str, Game, &str); 6] = [
    (
        "poe1_currency",
        Game::Poe1,
        include_str!("../tests/fixtures/poe1/currency-chaos-orb.txt"),
    ),
    (
        "poe1_rare_basic",
        Game::Poe1,
        include_str!("../tests/fixtures/poe1/rare-ring-basic.txt"),
    ),
    (
        "poe1_rare_advanced",
        Game::Poe1,
        include_str!("../tests/fixtures/poe1/rare-body-armour-advanced.txt"),
    ),
    (
        "poe1_gem",
        Game::Poe1,
        include_str!("../tests/fixtures/poe1/vaal-skill-gem.txt"),
    ),
    (
        "poe2_rare_advanced",
        Game::Poe2,
        include_str!("../tests/fixtures/poe2/ee2-item-all-the-modifier-types.txt"),
    ),
    (
        "poe2_waystone",
        Game::Poe2,
        include_str!("../tests/fixtures/poe2/ee2-map8-mod.txt"),
    ),
];

fn item(name: &str) -> (Game, &'static str) {
    ITEMS
        .iter()
        .find(|(label, ..)| *label == name)
        .map_or((Game::Poe1, ""), |(_, game, text)| (*game, *text))
}

const NAMES: [&str; 6] = [
    "poe1_currency",
    "poe1_rare_basic",
    "poe1_rare_advanced",
    "poe1_gem",
    "poe2_rare_advanced",
    "poe2_waystone",
];

#[divan::bench(args = NAMES)]
fn parse_item(bencher: Bencher<'_, '_>, name: &str) {
    let (game, text) = item(name);
    bencher.bench(|| parse(black_box(text), game, Language::English));
}

#[divan::bench(args = NAMES)]
fn serialize_item(bencher: Bencher<'_, '_>, name: &str) {
    let (game, text) = item(name);
    let parsed: Result<Item, ParseError> = parse(text, game, Language::English);
    bencher.bench(|| parsed.as_ref().map(|item| black_box(item).to_string()));
}
