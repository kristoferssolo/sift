//! Local wall-clock benchmarks for `sift-game` conversions

use divan::black_box;
use sift_game::{Game, UnknownGame};

fn main() {
    divan::main();
}

#[divan::bench(args = ["poe1", "poe2", "Path of Exile", "Path of Exile 2", "poe3"])]
fn parse_game(input: &str) -> Result<Game, UnknownGame> {
    black_box(input).parse()
}

#[divan::bench(args = [Game::Poe1, Game::Poe2])]
fn display_game(game: Game) -> String {
    black_box(game).to_string()
}

#[divan::bench(args = [Game::Poe1, Game::Poe2])]
fn round_trip_game(game: Game) -> Result<Game, UnknownGame> {
    let text = black_box(game).to_string();
    black_box(text.as_str()).parse()
}
