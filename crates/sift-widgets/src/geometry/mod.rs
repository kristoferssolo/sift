//! Pixel-snapped ornament geometry, independent of the GPU
//!
//! Widgets describe ornaments in logical pixels. At prepare time, when the
//! scale factor is known, these functions turn them into [`Quad`]s whose
//! edges sit on whole physical pixels. Neighbouring quads share snapped edges,
//! so a frame has no seams or overlaps at any scale.
mod frame;
mod separator;

use crate::atlas::Sprite;
use iced::{Color, Rectangle};

pub use frame::{FrameSpec, frame};
pub use separator::{SeparatorSpec, separator};

/// Rounds a logical coordinate to the nearest physical pixel edge
#[must_use]
pub fn snap(logical: f32, scale: f32) -> f32 {
    (logical * scale).round()
}

/// Scales a logical rectangle to physical pixels, without snapping
#[must_use]
pub fn scaled(rect: Rectangle, scale: f32) -> Rectangle {
    Rectangle {
        x: rect.x * scale,
        y: rect.y * scale,
        width: rect.width * scale,
        height: rect.height * scale,
    }
}

/// A rectangle in physical pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl PixelRect {
    #[must_use]
    pub const fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// Maps a quad's local coordinates to sprite-local positions
///
/// `s` runs left to right and `t` top to bottom across the quad, each from
/// 0 to 1. The sprite position is `origin + s * along_s + t * along_t`, which
/// expresses mirroring, rotation and cropping in one affine map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvMap {
    pub origin: [f32; 2],
    pub along_s: [f32; 2],
    pub along_t: [f32; 2],
}

impl UvMap {
    /// The whole sprite, unrotated
    pub const IDENTITY: Self = Self {
        origin: [0.0, 0.0],
        along_s: [1.0, 0.0],
        along_t: [0.0, 1.0],
    };

    /// A single sprite position everywhere, for flat fills
    #[must_use]
    pub const fn point(u: f32, v: f32) -> Self {
        Self {
            origin: [u, v],
            along_s: [0.0, 0.0],
            along_t: [0.0, 0.0],
        }
    }
}

/// The two colours an ornament is tinted with
///
/// The atlas stores coverage for a highlight ink and a base ink; the shader
/// draws the highlight over the base
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inks {
    pub highlight: Color,
    pub base: Color,
}

impl Inks {
    /// One colour for both inks
    #[must_use]
    pub const fn solid(color: Color) -> Self {
        Self {
            highlight: color,
            base: color,
        }
    }
}

/// One textured, pixel-snapped quad
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub rect: PixelRect,
    pub sprite: Sprite,
    pub uv: UvMap,
    pub inks: Inks,
    /// Opacity at the left and right edge, interpolated across the quad
    pub alpha: [f32; 2],
}

impl Quad {
    #[must_use]
    pub const fn new(rect: PixelRect, sprite: Sprite, uv: UvMap, inks: Inks) -> Self {
        Self {
            rect,
            sprite,
            uv,
            inks,
            alpha: [1.0, 1.0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_lands_on_whole_pixels() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for logical in [0.0, 0.4, 3.3, 34.0, 391.7] {
                let physical = snap(logical, scale);
                assert!(physical.fract().abs() < f32::EPSILON);
                assert!(logical.mul_add(-scale, physical).abs() <= 0.5);
            }
        }
    }
}
