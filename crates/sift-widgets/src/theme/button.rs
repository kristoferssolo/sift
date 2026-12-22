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
    /// A control that stays pressed: a raised fill, with accent text and an
    /// accent outline while `on`
    Toggle { on: bool },
    /// A whole row, such as a listing: raised while hovered or `open`
    Row { open: bool },
    /// One of several choices side by side, such as Show and Hide: filled
    /// in its tone while it is the chosen one
    Segment { on: Option<Tone> },
    /// A name in a list, such as a rule's base type: sunken, dim once it is
    /// not `on`, and outlined when it is the one the view is about
    Tag { on: bool, own: bool },
}

/// What a chosen segment says about its choice
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Accent,
    Positive,
    Negative,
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
            ButtonClass::Secondary
            | ButtonClass::Sunken
            | ButtonClass::Segment { on: None }
            | ButtonClass::Toggle { on: false }
                if hovered =>
            {
                (Some(c.frame), c.text)
            }
            ButtonClass::Secondary if pressed => (Some(c.surface_sunken), c.text),
            ButtonClass::Secondary | ButtonClass::Toggle { on: false } => {
                (Some(c.surface_raised), c.text)
            }
            ButtonClass::Sunken | ButtonClass::Tag { on: false, .. } => {
                (Some(c.surface_sunken), c.text_dim)
            }
            ButtonClass::Ghost if hovered => (None, c.text),
            ButtonClass::Ghost if pressed => (None, c.accent_strong),
            ButtonClass::Chip { on: true } | ButtonClass::Toggle { on: true } => {
                (Some(c.surface_raised), c.accent)
            }
            ButtonClass::Ghost
            | ButtonClass::Chip { on: false }
            | ButtonClass::Segment { on: None } => (None, c.text_dim),
            ButtonClass::Row { open } => (
                (open || hovered || pressed).then_some(c.surface_raised),
                c.text,
            ),
            ButtonClass::Segment { on: Some(tone) } => {
                let fill = match tone {
                    Tone::Accent => c.accent,
                    Tone::Positive => c.positive,
                    Tone::Negative => c.negative,
                };
                (Some(fill), c.on_accent)
            }
            ButtonClass::Tag { own: true, .. } => (Some(c.surface_sunken), c.accent),
            ButtonClass::Tag { .. } => (Some(c.surface_sunken), c.text),
        };
        let outline = match class {
            ButtonClass::Chip { on: true } | ButtonClass::Toggle { on: true } => Some(c.accent),
            ButtonClass::Chip { .. } | ButtonClass::Tag { .. } if hovered => {
                Some(c.frame_highlight)
            }
            ButtonClass::Tag { on: true, own } => own.then_some(c.accent),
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

    const CLASSES: [ButtonClass; 9] = [
        ButtonClass::Primary,
        ButtonClass::Secondary,
        ButtonClass::Sunken,
        ButtonClass::Ghost,
        ButtonClass::Chip { on: true },
        ButtonClass::Row { open: true },
        ButtonClass::Segment { on: None },
        ButtonClass::Tag {
            on: true,
            own: true,
        },
        ButtonClass::Tag {
            on: false,
            own: true,
        },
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
    fn chips_and_toggles_show_their_state_by_their_outline() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let outline = |on| {
                let class = ButtonClass::Chip { on };
                Catalog::style(&theme, &class, Status::Active).border.color
            };
            assert_eq!(outline(true), color(c.accent));
            assert_eq!(outline(false), color(c.frame));
            let toggle = |on| {
                let class = ButtonClass::Toggle { on };
                Catalog::style(&theme, &class, Status::Active).border.color
            };
            assert_eq!(toggle(true), color(c.accent));
            assert_eq!(toggle(false), Color::TRANSPARENT);
        }
    }

    #[test]
    fn a_chosen_segment_is_filled_in_its_tone() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let segment = |on| fill(&theme, ButtonClass::Segment { on }, Status::Active);
            assert_eq!(segment(Some(Tone::Positive)), Some(token(c.positive)));
            assert_eq!(segment(Some(Tone::Negative)), Some(token(c.negative)));
            assert_eq!(segment(None), None);
        }
    }

    #[test]
    fn a_tag_is_outlined_while_it_names_the_item() {
        for theme in THEMES {
            let outline = |on, own| {
                let class = ButtonClass::Tag { on, own };
                Catalog::style(&theme, &class, Status::Active).border.color
            };
            assert_eq!(outline(true, true), color(theme.tokens().color.accent));
            assert_eq!(outline(true, false), Color::TRANSPARENT);
            assert_eq!(outline(false, true), Color::TRANSPARENT);
        }
    }
}
