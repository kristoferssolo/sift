//! Local wall-clock benchmarks for loading and matching filters
//!
//! Budget: a 2 MB filter loads in under 10 ms (roadmap A7). The input repeats
//! the hand-written showcase filters, which mix every line shape, so it is
//! generated here instead of committed.

use std::sync::LazyLock;

use divan::{Bencher, black_box};
use sift_filter::{Context, Document};
use sift_game::Game;
use sift_item::{Language, parse};

fn main() {
    divan::main();
}

const SIZE: usize = 2 * 1024 * 1024;

/// Repeat a fixture until the text reaches 2 MiB
fn generate(fixture: &str) -> String {
    let copies = SIZE.div_ceil(fixture.len());
    fixture.repeat(copies)
}

static POE1: LazyLock<String> =
    LazyLock::new(|| generate(include_str!("../tests/fixtures/poe1/showcase.filter")));
static POE2: LazyLock<String> =
    LazyLock::new(|| generate(include_str!("../tests/fixtures/poe2/showcase.filter")));

#[divan::bench(args = [Game::Poe1, Game::Poe2])]
fn load_2mb(bencher: Bencher<'_, '_>, game: Game) {
    let text = match game {
        Game::Poe1 => POE1.as_str(),
        Game::Poe2 => POE2.as_str(),
    };
    bencher
        .with_inputs(|| text.to_owned())
        .bench_values(|text| Document::parse(black_box(text), game));
}

#[divan::bench(args = [Game::Poe1, Game::Poe2])]
fn serialize_2mb(bencher: Bencher<'_, '_>, game: Game) {
    let text = match game {
        Game::Poe1 => POE1.as_str(),
        Game::Poe2 => POE2.as_str(),
    };
    let document = Document::parse(text, game);
    bencher.bench(|| black_box(&document).to_string());
}

/// Worst case for a verdict: an item that no block matches in the 2 MiB
/// `PoE1` input, so every block is evaluated
#[divan::bench]
fn verdict_unmatched_2mb(bencher: Bencher<'_, '_>) {
    let text = POE1.replace("\nHide\n\tSetFontSize 18\n", "\n");
    let text = text.replace("ZanaMemory False", "ZanaMemory False\n\tRarity Unique");
    let document = Document::parse(text, Game::Poe1);
    let Ok(item) = parse(
        include_str!("../../sift-item/tests/fixtures/poe1/normal-superior-base.txt"),
        Game::Poe1,
        Language::English,
    ) else {
        return;
    };
    let context = Context::new(Game::Poe1);
    bencher.bench(|| document.verdict(black_box(&item), &context));
}
