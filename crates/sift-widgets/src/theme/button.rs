//! Button classes
use crate::theme::{SiftTheme, color};
use iced::{
    Background, Border,
    widget::button::{Catalog, Status, Style},
};

/// The emphasis of a button
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonClass {
    /// The main action, such as the Trade link: raised fill and body text
    #[default]
    Primary,
    /// A control on a sunken band, such as the header selectors
    Secondary,
    /// A quiet action, such as close: dim text without a fill
    Ghost,
}

/// Token colours for one class and status; `None` means transparent
struct Paint {
    background: Option<sift_theme::Color>,
    text: sift_theme::Color,
}

impl SiftTheme {
    const fn paint(&self, class: ButtonClass, status: Status) -> Paint {
        let c = &self.tokens.color;
        let (background, text) = match (class, status) {
            (_, Status::Disabled) => (None, c.text_disabled),
            (ButtonClass::Primary, Status::Active) => (Some(c.surface_raised), c.text),
            (ButtonClass::Secondary, Status::Active) => (Some(c.surface_sunken), c.text_dim),
            (ButtonClass::Primary, Status::Hovered) => (Some(c.frame), c.text),
            (ButtonClass::Secondary, Status::Hovered) => (Some(c.frame), c.text_dim),
            (ButtonClass::Primary | ButtonClass::Secondary, Status::Pressed) => {
                (Some(c.surface_sunken), c.text)
            }
            (ButtonClass::Ghost, Status::Active) => (None, c.text_dim),
            (ButtonClass::Ghost, Status::Hovered) => (None, c.text),
            (ButtonClass::Ghost, Status::Pressed) => (None, c.accent_strong),
        };
        Paint { background, text }
    }
}

impl Catalog for SiftTheme {
    type Class<'a> = ButtonClass;

    fn default<'a>() -> Self::Class<'a> {
        ButtonClass::default()
    }

    fn style(&self, class: &Self::Class<'_>, status: Status) -> Style {
        let paint = self.paint(*class, status);
        Style {
            background: paint.background.map(|bg| Background::Color(color(bg))),
            text_color: color(paint.text),
            border: Border {
                radius: self.tokens.radius.sm.0.into(),
                ..Border::default()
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
    fn disabled_buttons_use_disabled_text_without_fill() {
        for theme in THEMES {
            let disabled = color(theme.tokens().color.text_disabled);
            for class in CLASSES {
                let style = Catalog::style(&theme, &class, Status::Disabled);
                assert_eq!(style.text_color, disabled, "{class:?}");
                assert_eq!(style.background, None, "{class:?}");
            }
        }
    }

    #[test]
    fn filled_buttons_hover_to_the_frame_colour() {
        for theme in THEMES {
            let frame = Some(Background::Color(color(theme.tokens().color.frame)));
            let hovered = |class| Catalog::style(&theme, &class, Status::Hovered).background;
            assert_eq!(hovered(ButtonClass::Primary), frame);
            assert_eq!(hovered(ButtonClass::Secondary), frame);
            assert_eq!(hovered(ButtonClass::Ghost), None);
        }
    }
}
