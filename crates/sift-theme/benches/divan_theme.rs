//! Local wall-clock benchmarks for `sift-theme` token lookups

use divan::black_box;
use sift_game::Game;
use sift_theme::{Tokens, tokens};

fn main() {
    divan::main();
}

#[divan::bench(args = [Game::Poe1, Game::Poe2])]
const fn lookup_tokens(game: Game) -> &'static Tokens {
    tokens(black_box(game))
}
