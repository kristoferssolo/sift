//! `SiftTheme`: the iced theme built on `sift-theme` tokens
//!
//! Each widget catalog takes a semantic class enum. Both games share every
//! line of styling code and differ only in the tokens the theme carries.
mod button;
mod checkbox;
mod container;
mod pick_list;
mod rule;
mod scrollable;
mod slider;
mod svg;
mod text;
mod text_input;

use iced::{
    Color, Shadow, Vector,
    theme::{Base, Mode, Palette, Style},
};
use sift_game::Game;
use sift_theme::Tokens;

pub use button::{ButtonClass, Tone};
pub use checkbox::CheckboxClass;
pub use container::ContainerClass;
pub use pick_list::{MenuClass, PickListClass};
pub use rule::RuleClass;
pub use scrollable::ScrollableClass;
pub use slider::SliderClass;
pub use text::TextClass;
pub use text_input::TextInputClass;

/// The application theme for one game
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiftTheme {
    game: Game,
    tokens: &'static Tokens,
}

impl SiftTheme {
    #[must_use]
    pub const fn new(game: Game) -> Self {
        Self {
            game,
            tokens: sift_theme::tokens(game),
        }
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    #[must_use]
    pub const fn tokens(&self) -> &'static Tokens {
        self.tokens
    }
}

/// Converts a token colour to an iced colour
#[must_use]
pub fn color(color: sift_theme::Color) -> Color {
    Color::from_rgba8(color.r, color.g, color.b, color.alpha())
}

/// Converts a token shadow to an iced shadow
#[must_use]
pub fn shadow(shadow: sift_theme::Shadow) -> Shadow {
    Shadow {
        color: color(shadow.color),
        offset: Vector::new(shadow.x.0, shadow.y.0),
        blur_radius: shadow.blur.0,
    }
}

/// `from` moved towards `to` by `amount`, from 0 to 1
fn mix(from: Color, to: Color, amount: f32) -> Color {
    let channel = |from: f32, to: f32| (to - from).mul_add(amount, from);
    Color::from_rgba(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
        channel(from.a, to.a),
    )
}

impl Base for SiftTheme {
    /// Overlays never follow the OS light or dark preference
    fn default(_preference: Mode) -> Self {
        Self::new(Game::Poe1)
    }

    fn mode(&self) -> Mode {
        Mode::Dark
    }

    /// The window stays transparent so the overlay shows the game behind it
    fn base(&self) -> Style {
        Style {
            background_color: Color::TRANSPARENT,
            text_color: color(self.tokens.color.text),
        }
    }

    fn palette(&self) -> Option<Palette> {
        let c = &self.tokens.color;
        Some(Palette {
            background: color(c.surface),
            text: color(c.text),
            primary: color(c.accent),
            success: color(c.positive),
            warning: color(c.warning),
            danger: color(c.negative),
        })
    }

    fn name(&self) -> &str {
        match self.game {
            Game::Poe1 => "Sift PoE1",
            Game::Poe2 => "Sift PoE2",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Shared with the catalog tests in sibling modules
    pub(super) const THEMES: [SiftTheme; 2] =
        [SiftTheme::new(Game::Poe1), SiftTheme::new(Game::Poe2)];

    #[test]
    fn games_have_distinct_names_and_their_own_tokens() {
        let [poe1, poe2] = THEMES;
        assert_ne!(poe1.name(), poe2.name());
        assert_eq!(poe1.tokens(), &sift_theme::POE1);
        assert_eq!(poe2.tokens(), &sift_theme::POE2);
        for theme in THEMES {
            assert_eq!(theme.base().background_color, Color::TRANSPARENT);
            assert_eq!(theme.base().text_color, color(theme.tokens().color.text));
        }
    }

    #[test]
    fn converts_alpha_to_a_fraction() {
        let converted = color(sift_theme::Color::rgba(0xff, 0x00, 0x80, 0x33));
        assert_eq!(converted, Color::from_rgba8(255, 0, 128, 0.2));
    }
}
