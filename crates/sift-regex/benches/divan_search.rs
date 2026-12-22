//! Local wall-clock benchmarks for search generation
//!
//! The UI searches again on every click, so one search has to stay well
//! within a frame. The engine is built once per tool.

use divan::{Bencher, black_box};
use sift_data::baseline;
use sift_game::Game;
use sift_regex::{Engine, EntryId, Property, Request, Threshold, Tool};

fn main() {
    divan::main();
}

const POOLS: [(Game, Tool); 4] = [
    (Game::Poe1, Tool::Maps),
    (Game::Poe1, Tool::Flasks),
    (Game::Poe2, Tool::Waystones),
    (Game::Poe2, Tool::Flasks),
];

fn engine((game, tool): (Game, Tool)) -> Option<Engine> {
    Engine::new(game, tool, &baseline(game).ok()?).ok()
}

/// About `count` entries spread over the pool
fn some(engine: &Engine, count: usize) -> Vec<EntryId> {
    let step = engine.entries().len().checked_div(count).unwrap_or(1);
    engine
        .entries()
        .iter()
        .step_by(step.max(1))
        .take(count)
        .map(|entry| entry.id().clone())
        .collect()
}

#[divan::bench(args = POOLS, sample_count = 20)]
fn build(bencher: Bencher<'_, '_>, (game, tool): (Game, Tool)) {
    let Ok(tables) = baseline(game) else { return };
    bencher.bench_local(|| Engine::new(game, tool, black_box(&tables)).is_ok());
}

#[divan::bench(args = POOLS, consts = [5, 15, 40])]
fn exclude<const COUNT: usize>(bencher: Bencher<'_, '_>, pool: (Game, Tool)) {
    let Some(engine) = engine(pool) else { return };
    let request = Request {
        unwanted: some(&engine, COUNT),
        thresholds: vec![Threshold {
            property: Property::ItemLevel,
            min: 80,
        }],
        ..Request::default()
    };
    bencher.bench_local(|| engine.search(black_box(&request)));
}

/// The worst case: everything in the pool, far over the limit
#[divan::bench(args = POOLS, sample_count = 20)]
fn want_everything(bencher: Bencher<'_, '_>, pool: (Game, Tool)) {
    let Some(engine) = engine(pool) else { return };
    let request = Request {
        wanted: some(&engine, usize::MAX),
        ..Request::default()
    };
    bencher.bench_local(|| engine.search(black_box(&request)));
}
