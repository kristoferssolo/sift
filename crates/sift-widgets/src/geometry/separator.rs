//! The ornamental separator: a fading hairline broken by a centred ornament
//!
//! Matches the mock's `.sep`: the rule fades in over `fade` of the width,
//! stops `gap` either side of the centre, and the ornament sits centred on
//! it at its authored size.
use crate::{
    atlas::{self, Sprite},
    geometry::{Inks, PixelRect, Quad, UvMap, snap},
};
use iced::Rectangle;
use sift_game::Game;

/// The measurements and art of a separator
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeparatorSpec {
    /// Rule thickness in logical pixels
    pub hairline: f32,
    /// Fraction of the width over which each end fades in, 0 to 0.5
    pub fade: f32,
    /// Distance from the centre to where the rule stops
    pub gap: f32,
    /// Width of the ornament
    pub ornament_width: f32,
    pub ornament: Sprite,
    pub solid: Sprite,
}

impl SeparatorSpec {
    #[must_use]
    pub fn new(game: Game) -> Self {
        let tokens = sift_theme::tokens(game);
        Self {
            hairline: tokens.border.hairline.0,
            fade: (tokens.separator.fade.0 / 100.0).clamp(0.0, 0.5),
            gap: tokens.separator.gap.0,
            ornament_width: tokens.separator.ornament.0,
            ornament: atlas::SEPARATOR,
            solid: atlas::SOLID,
        }
    }
}

/// Appends the quads of a separator filling `bounds` at `scale` to `out`
pub fn separator(
    bounds: Rectangle,
    scale: f32,
    spec: &SeparatorSpec,
    color: iced::Color,
    out: &mut Vec<Quad>,
) {
    let inks = Inks::solid(color);
    let center = bounds.center();
    let top = snap(center.y - spec.hairline / 2.0, scale);
    // A rule never vanishes, whatever the scale
    let low = snap(center.y + spec.hairline / 2.0, scale).max(top + 1.0);
    let (left, right) = (bounds.x, bounds.x + bounds.width);
    let fade = bounds.width * spec.fade;
    let inner_left = (center.x - spec.gap).max(left + fade);
    let inner_right = (center.x + spec.gap).min(right - fade);
    let segments = [
        (left, left + fade, [0.0, 1.0]),
        (left + fade, inner_left, [1.0, 1.0]),
        (inner_right, right - fade, [1.0, 1.0]),
        (right - fade, right, [1.0, 0.0]),
    ];
    let flat = UvMap::point(0.5, 0.5);
    for (from, to, alpha) in segments {
        let rect = PixelRect::new(snap(from, scale), top, snap(to, scale), low);
        if !rect.is_empty() {
            out.push(Quad {
                alpha,
                ..Quad::new(rect, spec.solid, flat, inks)
            });
        }
    }

    let (_, height) = spec.ornament.logical_size();
    let width = spec.ornament_width.min(bounds.width);
    let crop = if spec.ornament_width > 0.0 {
        width / spec.ornament_width
    } else {
        0.0
    };
    let rect = PixelRect::new(
        snap(center.x - width / 2.0, scale),
        snap(center.y - height / 2.0, scale),
        snap(center.x + width / 2.0, scale),
        snap(center.y + height / 2.0, scale),
    );
    let uv = UvMap {
        origin: [(1.0 - crop) / 2.0, 0.0],
        along_s: [crop, 0.0],
        along_t: [0.0, 1.0],
    };
    if !rect.is_empty() {
        out.push(Quad::new(rect, spec.ornament, uv, inks));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Color, Point, Size};

    fn quads(width: f32, scale: f32) -> Vec<Quad> {
        let bounds = Rectangle::new(Point::new(20.2, 40.0), Size::new(width, 12.0));
        let mut out = Vec::new();
        separator(
            bounds,
            scale,
            &SeparatorSpec::new(Game::Poe1),
            Color::WHITE,
            &mut out,
        );
        out
    }

    #[test]
    fn rule_fades_at_both_ends_and_breaks_for_the_ornament() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let quads = quads(352.0, scale);
            let alphas: Vec<_> = quads.iter().map(|quad| quad.alpha).collect();
            assert_eq!(
                alphas,
                [[0.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 0.0], [1.0, 1.0]]
            );
            let rules = &quads[..4];
            assert_eq!(rules[0].rect.x1, rules[1].rect.x0);
            assert_eq!(rules[2].rect.x1, rules[3].rect.x0);
            assert!(
                rules[1].rect.x1 < rules[2].rect.x0,
                "gap around the ornament"
            );
            for rule in rules {
                assert!(rule.rect.y1 - rule.rect.y0 >= 1.0);
            }
            let ornament = quads[4];
            assert_eq!(ornament.sprite, atlas::SEPARATOR);
            let mid = f32::midpoint(ornament.rect.x0, ornament.rect.x1);
            assert!((20.2_f32 + 176.0).mul_add(-scale, mid).abs() <= 1.0);
        }
    }

    #[test]
    fn narrow_separators_crop_the_ornament() {
        let quads = quads(40.0, 1.0);
        let ornament = quads.last().unwrap();
        assert!(ornament.rect.x1 - ornament.rect.x0 <= 40.0);
        assert!(ornament.uv.along_s[0] < 1.0);
    }
}
