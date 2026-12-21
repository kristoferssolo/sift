//! Layer 4 toolkit-independent placeholder tokens pending D2
use sift_game::Game;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);
pub struct Spacing(pub u32);
pub struct Palette {
    pub accent: Color,
    pub gap: Spacing,
}

#[must_use]
pub const fn palette(game: Game) -> Palette {
    Palette {
        accent: match game {
            Game::Poe1 => Color(227, 192, 132),
            Game::Poe2 => Color(152, 206, 214),
        },
        gap: Spacing(12),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn games_have_distinct_accents() {
        assert_ne!(palette(Game::Poe1).accent, palette(Game::Poe2).accent);
    }
}
