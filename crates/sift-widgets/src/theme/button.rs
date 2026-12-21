//! Button classes
use crate::theme::{SiftTheme, color, shadow};
use iced::{
    Background, Border, Shadow,
    widget::button::{Catalog, Status, Style},
};

/// The emphasis of a button
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonClass {
    /// The main action: gilt fill
    #[default]
    Primary,
    /// A secondary action: raised stone with accent text
    Secondary,
    /// A quiet action: text only until hovered or pressed
    Ghost,
}

/// Token colours for one class and status; `None` means transparent
struct Paint {
    background: Option<sift_theme::Color>,
    text: sift_theme::Color,
    border: Option<sift_theme::Color>,
    glow: bool,
}

impl SiftTheme {
    const fn paint(&self, class: ButtonClass, status: Status) -> Paint {
        let c = &self.tokens.color;
        let (background, text, border) = match (class, status) {
            (ButtonClass::Ghost, Status::Disabled) => (None, c.text_disabled, None),
            (_, Status::Disabled) => (None, c.text_disabled, Some(c.text_disabled)),
            (ButtonClass::Primary, Status::Active) => {
                (Some(c.accent), c.on_accent, Some(c.frame_highlight))
            }
            (ButtonClass::Primary, Status::Hovered) => {
                (Some(c.accent_strong), c.on_accent, Some(c.focus))
            }
            (ButtonClass::Primary, Status::Pressed) => (Some(c.accent), c.on_accent, Some(c.frame)),
            (ButtonClass::Secondary, Status::Active) => {
                (Some(c.surface_raised), c.accent, Some(c.frame_highlight))
            }
            (ButtonClass::Secondary, Status::Hovered) => (
                Some(c.surface_raised),
                c.accent_strong,
                Some(c.frame_highlight),
            ),
            (ButtonClass::Secondary, Status::Pressed) => {
                (Some(c.surface_sunken), c.accent, Some(c.frame))
            }
            (ButtonClass::Ghost, Status::Active) => (None, c.text_dim, None),
            (ButtonClass::Ghost, Status::Hovered) => (None, c.text, None),
            (ButtonClass::Ghost, Status::Pressed) => (Some(c.surface_sunken), c.accent, None),
        };
        let glow = matches!(status, Status::Hovered) && !matches!(class, ButtonClass::Ghost);
        Paint {
            background,
            text,
            border,
            glow,
        }
    }
}

impl Catalog for SiftTheme {
    type Class<'a> = ButtonClass;

    fn default<'a>() -> Self::Class<'a> {
        ButtonClass::default()
    }

    fn style(&self, class: &Self::Class<'_>, status: Status) -> Style {
        let t = self.tokens;
        let paint = self.paint(*class, status);
        Style {
            background: paint.background.map(|bg| Background::Color(color(bg))),
            text_color: color(paint.text),
            border: Border {
                color: paint.border.map_or(iced::Color::TRANSPARENT, color),
                width: t.border.hairline.0,
                radius: t.radius.none.0.into(),
            },
            shadow: if paint.glow {
                shadow(t.glow.accent)
            } else {
                Shadow::default()
            },
            ..Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    const CLASSES: [ButtonClass; 3] = [
        ButtonClass::Primary,
        ButtonClass::Secondary,
        ButtonClass::Ghost,
    ];

    #[test]
    fn disabled_buttons_use_disabled_text_without_fill_or_glow() {
        for theme in THEMES {
            let disabled = color(theme.tokens().color.text_disabled);
            for class in CLASSES {
                let style = Catalog::style(&theme, &class, Status::Disabled);
                assert_eq!(style.text_color, disabled, "{class:?}");
                assert_eq!(style.background, None, "{class:?}");
                assert_eq!(style.shadow, Shadow::default(), "{class:?}");
            }
        }
    }

    #[test]
    fn hover_glows_except_on_ghost_buttons() {
        for theme in THEMES {
            let glow = shadow(theme.tokens().glow.accent);
            let hovered = |class| Catalog::style(&theme, &class, Status::Hovered).shadow;
            assert_eq!(hovered(ButtonClass::Primary), glow);
            assert_eq!(hovered(ButtonClass::Secondary), glow);
            assert_eq!(hovered(ButtonClass::Ghost), Shadow::default());
        }
    }
}
