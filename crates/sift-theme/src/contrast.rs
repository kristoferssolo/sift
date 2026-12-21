//! WCAG contrast against the worst-case surface text sits on
use crate::{Color, Tokens};

/// An opaque sRGB colour with channels from 0 to 1, for compositing
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Srgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// Linear interpolation written as one fused multiply-add
fn mix(bottom: f32, top: f32, alpha: f32) -> f32 {
    (top - bottom).mul_add(alpha, bottom)
}

/// Linearizes one sRGB channel (WCAG 2.x relative luminance)
fn linear(channel: f32) -> f32 {
    if channel <= 0.040_45 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

impl From<Color> for Srgb {
    /// Drops the alpha channel
    fn from(color: Color) -> Self {
        Self {
            r: f32::from(color.r) / 255.0,
            g: f32::from(color.g) / 255.0,
            b: f32::from(color.b) / 255.0,
        }
    }
}

impl Srgb {
    /// Composites `top` at `alpha` over this colour, ignoring `top`'s own alpha
    #[must_use]
    pub fn overlay(self, top: Color, alpha: f32) -> Self {
        let top = Self::from(top);
        Self {
            r: mix(self.r, top.r, alpha),
            g: mix(self.g, top.g, alpha),
            b: mix(self.b, top.b, alpha),
        }
    }

    /// WCAG 2.x relative luminance
    #[must_use]
    pub fn luminance(self) -> f32 {
        0.0722_f32.mul_add(
            linear(self.b),
            0.2126_f32.mul_add(linear(self.r), 0.7152 * linear(self.g)),
        )
    }

    /// WCAG 2.x contrast ratio, from 1 to 21
    #[must_use]
    pub fn contrast(self, other: Self) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Contrast of `text` drawn at its own alpha on this background
    #[must_use]
    pub fn text_contrast(self, text: Color) -> f32 {
        self.overlay(text, text.alpha()).contrast(self)
    }
}

impl Tokens {
    /// The lightest surface text can sit on: `color.surface` at
    /// `surface.alpha` over `backdrop.peak`, lightened by `surface.sheen-peak`
    #[must_use]
    pub fn worst_case_surface(&self) -> Srgb {
        let sheen = self.surface.sheen_peak;
        Srgb::from(self.backdrop.peak)
            .overlay(self.color.surface, self.surface.alpha)
            .overlay(sheen, sheen.alpha())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ModKind, POE1, POE2, Rarity};

    /// WCAG AA for body text
    const AA: f32 = 4.5;

    fn text_colors(tokens: &Tokens) -> Vec<(String, Color)> {
        let c = &tokens.color;
        let mut colors = vec![
            ("color.text".to_owned(), c.text),
            ("color.text-dim".to_owned(), c.text_dim),
            ("color.accent".to_owned(), c.accent),
            ("color.accent-strong".to_owned(), c.accent_strong),
            ("color.frame-highlight".to_owned(), c.frame_highlight),
            ("color.positive".to_owned(), c.positive),
            ("color.negative".to_owned(), c.negative),
            ("color.warning".to_owned(), c.warning),
            ("color.focus".to_owned(), c.focus),
        ];
        colors.extend(
            Rarity::ALL
                .map(|r| (format!("rarity {r:?}"), tokens.rarity.get(r)))
                .into_iter()
                .chain(ModKind::ALL.map(|m| (format!("mod {m:?}"), tokens.mods.get(m)))),
        );
        colors
    }

    #[test]
    fn text_colors_reach_aa_on_the_worst_case_surface() {
        for (game, tokens) in [("PoE1", &POE1), ("PoE2", &POE2)] {
            let surface = tokens.worst_case_surface();
            for (name, color) in text_colors(tokens) {
                let ratio = surface.text_contrast(color);
                assert!(ratio >= AA, "{game} {name}: {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn contrast_matches_wcag_reference_values() {
        let black = Srgb::from(Color::rgba(0, 0, 0, 255));
        let white = Srgb::from(Color::rgba(255, 255, 255, 255));
        assert!((black.contrast(white) - 21.0).abs() < 1e-4);
        assert!((white.contrast(white) - 1.0).abs() < 1e-6);
        // #777777 on white is the classic 4.48:1 near miss
        let grey = Srgb::from(Color::rgba(0x77, 0x77, 0x77, 255));
        assert!((grey.contrast(white) - 4.48).abs() < 0.01);
    }

    #[test]
    fn translucent_text_loses_contrast() {
        let black = Srgb::from(Color::rgba(0, 0, 0, 255));
        assert!((black.text_contrast(Color::rgba(255, 255, 255, 255)) - 21.0).abs() < 1e-4);
        assert!((black.text_contrast(Color::rgba(255, 255, 255, 0)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn compositing_mixes_by_alpha() {
        let black = Srgb::from(Color::rgba(0, 0, 0, 255));
        let mixed = black.overlay(Color::rgba(255, 255, 255, 255), 0.25);
        assert!((mixed.r - 0.25).abs() < 1e-6);
    }
}
