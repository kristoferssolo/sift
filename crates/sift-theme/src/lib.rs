//! Layer 4 design tokens as toolkit-free values
//!
//! `crates/sift-theme/tokens.toml` is the single token source. `cargo xtask
//! codegen` turns it into [`schema`], the [`POE1`] and [`POE2`] constants and
//! `docs/design/tokens.css`; never edit the generated files by hand. Both
//! games share one schema and differ only in values.
mod contrast;
// Generated modules keep the generator's layout
#[rustfmt::skip]
pub mod schema;
mod semantic;
mod value;
#[rustfmt::skip]
mod values;

use sift_game::Game;

pub use contrast::Srgb;
pub use schema::Tokens;
pub use semantic::{ModKind, Rarity};
pub use value::{Color, CubicBezier, Em, FontStack, FontWeight, Percent, Px, Shadow};
pub use values::{POE1, POE2};

/// The tokens of one game
#[must_use]
pub const fn tokens(game: Game) -> &'static Tokens {
    match game {
        Game::Poe1 => &POE1,
        Game::Poe2 => &POE2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_resolve_to_their_own_tokens() {
        assert_eq!(tokens(Game::Poe1), &POE1);
        assert_eq!(tokens(Game::Poe2), &POE2);
        assert_ne!(POE1.color.surface, POE2.color.surface);
    }
}
