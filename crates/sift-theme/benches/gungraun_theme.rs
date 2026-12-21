//! Linux Valgrind instruction-count benchmarks for `sift-theme`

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
use sift_game::Game;
#[cfg(target_os = "linux")]
use sift_theme::{Tokens, tokens};

#[cfg(target_os = "linux")]
#[library_benchmark]
#[benches::games(Game::Poe1, Game::Poe2)]
fn lookup_tokens(game: Game) -> &'static Tokens {
    tokens(black_box(game))
}

#[cfg(target_os = "linux")]
library_benchmark_group!(name = theme_lookups, benchmarks = [lookup_tokens]);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = theme_lookups);

#[cfg(not(target_os = "linux"))]
fn main() {}
