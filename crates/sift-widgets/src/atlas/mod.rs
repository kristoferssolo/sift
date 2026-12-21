//! The ornament atlas: frame, edge and separator art packed into one texture
//!
//! `cargo xtask atlas` renders the SVG sources in `assets/ornaments` into
//! `atlas.png` and the [`Sprite`] table in `sprites.rs`. Each texel holds two
//! coverage masks: red for the highlight ink and green for the base ink. The
//! ornament shader tints them with token colours, so one atlas serves both
//! games and every rarity.
#[rustfmt::skip]
mod sprites;

use image::{ImageError, ImageFormat, RgbaImage};
use sift_game::Game;

pub use sprites::{CORNER, EDGE_POE1, EDGE_POE2, HEIGHT, SCALE, SEPARATOR, SOLID, WIDTH};

/// The atlas PNG, embedded so the binary needs no asset lookup
pub const PNG: &[u8] = include_bytes!("atlas.png");

/// A sprite's texel rectangle in the atlas, excluding its gutter
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sprite {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Sprite {
    #[must_use]
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The authored size in logical pixels
    #[must_use]
    pub fn logical_size(self) -> (f32, f32) {
        let scale = f32::from(SCALE);
        (
            f32::from(self.width) / scale,
            f32::from(self.height) / scale,
        )
    }

    /// Converts a sprite-local position (0 to 1 on each axis) to atlas UV
    #[must_use]
    pub fn uv(self, [u, v]: [f32; 2]) -> [f32; 2] {
        [
            u.mul_add(f32::from(self.width), f32::from(self.x)) / f32::from(WIDTH),
            v.mul_add(f32::from(self.height), f32::from(self.y)) / f32::from(HEIGHT),
        ]
    }

    /// Converts a sprite-local direction to an atlas UV direction
    #[must_use]
    pub fn uv_delta(self, [u, v]: [f32; 2]) -> [f32; 2] {
        [
            u * f32::from(self.width) / f32::from(WIDTH),
            v * f32::from(self.height) / f32::from(HEIGHT),
        ]
    }
}

/// The edge tile of a game; its width is one period of the dot chain
#[must_use]
pub const fn edge(game: Game) -> Sprite {
    match game {
        Game::Poe1 => EDGE_POE1,
        Game::Poe2 => EDGE_POE2,
    }
}

/// Decodes the embedded atlas
///
/// # Errors
///
/// Fails only if the embedded PNG is corrupt, which a test rules out
pub fn decode() -> Result<RgbaImage, ImageError> {
    image::load_from_memory_with_format(PNG, ImageFormat::Png).map(|image| image.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_atlas_matches_the_sprite_table() {
        let image = decode().unwrap();
        assert_eq!(image.dimensions(), (u32::from(WIDTH), u32::from(HEIGHT)));
        for sprite in [CORNER, EDGE_POE1, EDGE_POE2, SEPARATOR, SOLID] {
            assert!(u32::from(sprite.x) + u32::from(sprite.width) <= u32::from(WIDTH));
            assert!(u32::from(sprite.y) + u32::from(sprite.height) <= u32::from(HEIGHT));
        }
        // The solid sprite has full coverage in both inks
        let solid = image.get_pixel(u32::from(SOLID.x) + 1, u32::from(SOLID.y) + 1);
        assert_eq!((solid[0], solid[1]), (255, 255));
    }

    #[test]
    fn edge_tiles_match_each_games_frame_tokens() {
        for game in [Game::Poe1, Game::Poe2] {
            let tokens = sift_theme::tokens(game);
            let (width, height) = edge(game).logical_size();
            assert!((width - tokens.frame.dot_gap.0).abs() < f32::EPSILON);
            let thickness = tokens.frame.inset.0 + tokens.border.hairline.0;
            assert!((height - thickness).abs() < f32::EPSILON);
            let (corner, _) = CORNER.logical_size();
            assert!((corner - tokens.frame.corner.0).abs() < f32::EPSILON);
        }
    }
}
