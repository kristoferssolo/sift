//! Button classes
use crate::theme::{SiftTheme, color, mix};
use iced::{
    Background, Border, Color,
    widget::button::{Catalog, Status, Style},
};

/// The emphasis of a button
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonClass {
    /// The main action and the open tab, such as Search: the accent fill
    #[default]
    Primary,
    /// Any other control on the panel, such as a closed tab: raised fill
    Secondary,
    /// A control on a raised row, such as Whisper: sunken fill and dim text
    Sunken,
    /// A quiet action, such as the loot filter verdict: dim text without a
    /// fill
    Ghost,
    /// A pill that switches a filter: outlined, and raised with an accent
    /// outline while `on`
    Chip { on: bool },
    /// A whole row, such as a listing: raised while hovered or `open`
    Row { open: bool },
}

/// Token colours for one class and status; `None` means transparent
struct Paint {
    background: Option<Color>,
    text: sift_theme::Color,
    outline: Option<sift_theme::Color>,
}

impl SiftTheme {
    fn paint(&self, class: ButtonClass, status: Status) -> Paint {
        let c = &self.tokens.color;
        let hovered = status == Status::Hovered;
        let pressed = status == Status::Pressed;
        let (background, text) = match class {
            _ if status == Status::Disabled => (None, c.text_disabled),
            ButtonClass::Primary if hovered => {
                let fill = mix(color(c.accent), color(c.accent_strong), 0.25);
                return Paint {
                    background: Some(fill),
                    text: c.on_accent,
                    outline: None,
                };
            }
            ButtonClass::Primary => (Some(c.accent), c.on_accent),
            ButtonClass::Secondary | ButtonClass::Sunken if hovered => (Some(c.frame), c.text),
            ButtonClass::Secondary if pressed => (Some(c.surface_sunken), c.text),
            ButtonClass::Secondary => (Some(c.surface_raised), c.text),
            ButtonClass::Sunken => (Some(c.surface_sunken), c.text_dim),
            ButtonClass::Ghost if hovered => (None, c.text),
            ButtonClass::Ghost if pressed => (None, c.accent_strong),
            ButtonClass::Chip { on: true } => (Some(c.surface_raised), c.accent),
            ButtonClass::Ghost | ButtonClass::Chip { on: false } => (None, c.text_dim),
            ButtonClass::Row { open } => (
                (open || hovered || pressed).then_some(c.surface_raised),
                c.text,
            ),
        };
        let outline = match class {
            ButtonClass::Chip { on: true } => Some(c.accent),
            ButtonClass::Chip { on: false } if hovered => Some(c.frame_highlight),
            ButtonClass::Chip { on: false } => Some(c.frame),
            _ => None,
        };
        Paint {
            background: background.map(color),
            text,
            outline,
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
        let radius = match class {
            ButtonClass::Chip { .. } => t.radius.round,
            ButtonClass::Row { .. } => t.radius.none,
            _ => t.radius.md,
        };
        Style {
            background: paint.background.map(Background::Color),
            text_color: color(paint.text),
            border: Border {
                color: paint.outline.map_or(Color::TRANSPARENT, color),
                width: paint.outline.map_or(0.0, |_| t.border.hairline.0),
                radius: radius.0.into(),
            },
            ..Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    const CLASSES: [ButtonClass; 6] = [
        ButtonClass::Primary,
        ButtonClass::Secondary,
        ButtonClass::Sunken,
        ButtonClass::Ghost,
        ButtonClass::Chip { on: true },
        ButtonClass::Row { open: true },
    ];

    fn fill(theme: &SiftTheme, class: ButtonClass, status: Status) -> Option<Background> {
        Catalog::style(theme, &class, status).background
    }

    fn token(token: sift_theme::Color) -> Background {
        Background::Color(color(token))
    }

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
    fn only_the_main_action_takes_the_accent_fill() {
        for theme in THEMES {
            let accent = Some(token(theme.tokens().color.accent));
            for class in CLASSES {
                let filled = fill(&theme, class, Status::Active) == accent;
                assert_eq!(filled, class == ButtonClass::Primary, "{class:?}");
            }
        }
    }

    #[test]
    fn controls_hover_to_the_frame_colour_and_rows_rise() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let hovered = |class| fill(&theme, class, Status::Hovered);
            assert_eq!(hovered(ButtonClass::Secondary), Some(token(c.frame)));
            assert_eq!(hovered(ButtonClass::Sunken), Some(token(c.frame)));
            assert_eq!(hovered(ButtonClass::Ghost), None);
            let row = ButtonClass::Row { open: false };
            assert_eq!(hovered(row), Some(token(c.surface_raised)));
            assert_eq!(fill(&theme, row, Status::Active), None);
        }
    }

    #[test]
    fn a_chip_shows_its_state_by_its_outline() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let outline = |on| {
                let class = ButtonClass::Chip { on };
                Catalog::style(&theme, &class, Status::Active).border.color
            };
            assert_eq!(outline(true), color(c.accent));
            assert_eq!(outline(false), color(c.frame));
        }
    }
}
