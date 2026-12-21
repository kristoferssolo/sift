//! Local wall-clock benchmarks for `sift-theme` token lookups

use divan::black_box;
use sift_game::Game;
use sift_theme::{Palette, palette};

fn main() {
    divan::main();
}

#[divan::bench(args = [Game::Poe1, Game::Poe2])]
const fn lookup_palette(game: Game) -> Palette {
    palette(black_box(game))
}
