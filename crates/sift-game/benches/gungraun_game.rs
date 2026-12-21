//! Linux Valgrind instruction-count benchmarks for `sift-game`

#![cfg_attr(
    target_os = "linux",
    expect(
        clippy::significant_drop_tightening,
        reason = "gungraun #[library_benchmark] macro expansion holds an internal __lock temporary"
    )
)]

#[cfg(target_os = "linux")]
use std::hint::black_box;

#[cfg(target_os = "linux")]
use gungraun::prelude::*;
#[cfg(target_os = "linux")]
use sift_game::{Game, UnknownGame};

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::inputs("poe1", "poe2", "Path of Exile", "Path of Exile 2", "poe3")]
fn parse_game(input: &str) -> Result<Game, UnknownGame> {
    black_box(input).parse()
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::games(Game::Poe1, Game::Poe2)]
fn display_game(game: Game) -> String {
    black_box(game).to_string()
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::games(Game::Poe1, Game::Poe2)]
fn round_trip_game(game: Game) -> Result<Game, UnknownGame> {
    let text = black_box(game).to_string();
    black_box(text.as_str()).parse()
}

#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = game_conversions,
    benchmarks = [parse_game, display_game, round_trip_game]
);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = game_conversions);

#[cfg(not(target_os = "linux"))]
fn main() {}
