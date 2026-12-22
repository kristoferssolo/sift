//! The card's lengths at its full and its compact width, from the tokens

use sift_theme::Tokens;

/// Lengths that shrink on a narrow card
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Metrics {
    /// Side padding of the card
    pub(super) pad_x: f32,
    /// Width of one bound field
    pub(super) bound_width: f32,
}

impl Metrics {
    /// The metrics for a card `width` logical pixels wide; one no wider than
    /// a large panel is compact
    pub(super) fn new(tokens: &Tokens, width: f32) -> Self {
        let space = &tokens.space;
        let toggle = tokens.toggle.width.0;
        if width <= tokens.panel.lg_width.0 {
            Self {
                pad_x: space.md.0,
                bound_width: toggle + space.lg.0,
            }
        } else {
            Self {
                pad_x: tokens.density.pad_x.0,
                bound_width: toggle + space.xxl.0,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sift_game::Game;

    use super::*;

    #[test]
    fn a_narrow_card_tightens_and_leaves_room_for_the_mod_text() {
        for game in [Game::Poe1, Game::Poe2] {
            let tokens = sift_theme::tokens(game);
            let full = Metrics::new(tokens, tokens.card.width.0);
            let compact = Metrics::new(tokens, tokens.panel.lg_width.0);
            assert!(compact.pad_x < full.pad_x);
            assert!(compact.bound_width < full.bound_width);
            for width in [tokens.card.width.0, tokens.panel.lg_width.0, 300.0] {
                let metrics = Metrics::new(tokens, width);
                let bounds = metrics.bound_width.mul_add(2.0, metrics.pad_x * 2.0);
                assert!(width - bounds > width / 2.0, "{game:?} at {width}");
            }
        }
    }
}
