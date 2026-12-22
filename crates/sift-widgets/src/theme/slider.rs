//! Slider classes
use iced::{
    Background, Border, Color,
    widget::slider::{Catalog, Handle, HandleShape, Rail, Status, Style},
};

use crate::theme::{SiftTheme, color};

/// The one look of every slider: an accent rail up to a round handle
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SliderClass;

/// How much thinner the rail is than the handle
const RAIL: f32 = 0.25;

impl Catalog for SiftTheme {
    type Class<'a> = SliderClass;

    fn default<'a>() -> Self::Class<'a> {
        SliderClass
    }

    fn style(&self, _class: &Self::Class<'_>, status: Status) -> Style {
        let t = self.tokens;
        let c = &t.color;
        let handle = match status {
            Status::Active => c.accent,
            Status::Hovered | Status::Dragged => c.accent_strong,
        };
        let size = t.toggle.knob.0;
        Style {
            rail: Rail {
                backgrounds: (
                    Background::Color(color(c.accent)),
                    Background::Color(color(c.frame)),
                ),
                width: size * RAIL,
                border: Border {
                    radius: t.radius.round.0.into(),
                    ..Border::default()
                },
            },
            handle: Handle {
                shape: HandleShape::Circle { radius: size / 2.0 },
                background: Background::Color(color(handle)),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn the_handle_brightens_under_the_pointer() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let handle = |status| {
                Catalog::style(&theme, &SliderClass, status)
                    .handle
                    .background
            };
            assert_eq!(handle(Status::Active), Background::Color(color(c.accent)));
            for status in [Status::Hovered, Status::Dragged] {
                assert_eq!(handle(status), Background::Color(color(c.accent_strong)));
            }
        }
    }
}
