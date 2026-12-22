//! Text input classes
use crate::theme::{SiftTheme, color};
use iced::{
    Background, Border,
    border::{self, Radius},
    widget::text_input::{Catalog, Status, Style},
};

/// The shape of a text input
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextInputClass {
    /// A standalone field with every corner rounded
    #[default]
    Field,
    /// A standalone field on the panel rather than on a sunken band
    Sunken,
    /// The lower bound of a min and max pair: left corners rounded
    Min,
    /// The upper bound of a min and max pair: right corners rounded
    Max,
    /// A standalone field whose value cannot be used: outlined as a warning
    Invalid,
}

impl TextInputClass {
    fn radius(self, value: f32) -> Radius {
        match self {
            Self::Field | Self::Sunken | Self::Invalid => border::radius(value),
            Self::Min => border::left(value),
            Self::Max => border::right(value),
        }
    }
}

impl Catalog for SiftTheme {
    type Class<'a> = TextInputClass;

    fn default<'a>() -> Self::Class<'a> {
        TextInputClass::default()
    }

    fn style(&self, class: &Self::Class<'_>, status: Status) -> Style {
        let t = self.tokens;
        let c = &t.color;
        let (edge, width) = match status {
            Status::Active | Status::Hovered if *class == TextInputClass::Invalid => {
                (Some(c.warning), t.border.hairline.0)
            }
            Status::Focused { .. } if *class == TextInputClass::Invalid => {
                (Some(c.warning), t.focus.width.0)
            }
            Status::Active | Status::Disabled => (None, 0.0),
            Status::Hovered => (Some(c.frame_highlight), t.border.hairline.0),
            Status::Focused { .. } => (Some(c.focus), t.focus.width.0),
        };
        let value = match status {
            Status::Disabled => c.text_disabled,
            Status::Active | Status::Hovered | Status::Focused { .. } => c.text,
        };
        let background = match class {
            TextInputClass::Sunken => c.surface_sunken,
            // These sit on sunken bands, such as the mod list
            TextInputClass::Field
            | TextInputClass::Min
            | TextInputClass::Max
            | TextInputClass::Invalid => c.surface_raised,
        };
        Style {
            background: Background::Color(color(background)),
            border: Border {
                color: edge.map_or(iced::Color::TRANSPARENT, color),
                width,
                radius: class.radius(t.radius.sm.0),
            },
            icon: color(c.text_dim),
            placeholder: color(c.text_dim),
            value: color(value),
            selection: color(c.frame_highlight).scale_alpha(0.4),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn bounds_round_only_their_outer_corners() {
        let style = |class| {
            Catalog::style(&THEMES[0], &class, Status::Active)
                .border
                .radius
        };
        let sm = THEMES[0].tokens().radius.sm.0;
        assert_eq!(style(TextInputClass::Min), border::left(sm));
        assert_eq!(style(TextInputClass::Max), border::right(sm));
        assert_eq!(style(TextInputClass::Field), border::radius(sm));
    }

    #[test]
    fn focus_draws_the_focus_ring() {
        for theme in THEMES {
            let t = theme.tokens();
            let focused = Status::Focused { is_hovered: false };
            let border = Catalog::style(&theme, &TextInputClass::Field, focused).border;
            assert_eq!(border.color, color(t.color.focus));
            assert!((border.width - t.focus.width.0).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn an_unusable_value_is_outlined_with_and_without_focus() {
        for theme in THEMES {
            let warning = color(theme.tokens().color.warning);
            for status in [Status::Active, Status::Focused { is_hovered: false }] {
                let border = Catalog::style(&theme, &TextInputClass::Invalid, status).border;
                assert_eq!(border.color, warning);
                assert!(border.width > 0.0);
            }
        }
    }
}
