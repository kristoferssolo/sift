//! The tab's lengths at its full and its compact width, from the tokens

use sift_theme::Tokens;

/// Lengths that shrink in a narrow window
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::tabs) struct Metrics {
    /// Leaves out art and secondary icons
    pub(in crate::tabs) compact: bool,
    /// Side padding of the tab
    pub(in crate::tabs) pad_x: f32,
    /// Width of one bound field
    pub(in crate::tabs) bound_width: f32,
}

impl Metrics {
    /// The metrics for a tab `width` logical pixels wide
    pub(in crate::tabs) fn new(tokens: &Tokens, width: f32) -> Self {
        let space = &tokens.space;
        let toggle = tokens.toggle.width.0;
        let compact = width <= tokens.panel.compact_width.0;
        let (pad_x, extra) = if compact {
            (space.md.0, space.lg.0)
        } else {
            (tokens.density.pad_x.0, space.xxl.0)
        };
        Self {
            compact,
            pad_x,
            bound_width: toggle + extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use sift_game::Game;

    use super::*;

    #[test]
    fn a_narrow_tab_tightens_and_leaves_room_for_the_mod_text() {
        for game in [Game::Poe1, Game::Poe2] {
            let tokens = sift_theme::tokens(game);
            let full = Metrics::new(tokens, tokens.card.width.0);
            let compact = Metrics::new(tokens, tokens.panel.compact_width.0);
            assert!(compact.compact && !full.compact);
            assert!(compact.pad_x < full.pad_x);
            assert!(compact.bound_width < full.bound_width);
            for width in [tokens.card.width.0, tokens.panel.compact_width.0, 300.0] {
                let metrics = Metrics::new(tokens, width);
                let bounds = metrics.bound_width.mul_add(2.0, metrics.pad_x * 2.0);
                assert!(width - bounds > width / 2.0, "{game:?} at {width}");
            }
        }
    }
}
