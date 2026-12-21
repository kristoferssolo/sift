//! Checkbox classes
use crate::theme::{SiftTheme, color};
use iced::{
    Background, Border,
    widget::checkbox::{Catalog, Status, Style},
};

/// How a checkbox marks its state
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CheckboxClass {
    /// An accent fill when checked, as on mod lines; the label turns from
    /// dim to the strong accent
    #[default]
    Accent,
}

impl Catalog for SiftTheme {
    type Class<'a> = CheckboxClass;

    fn default<'a>() -> Self::Class<'a> {
        CheckboxClass::default()
    }

    fn style(&self, class: &Self::Class<'_>, status: Status) -> Style {
        let CheckboxClass::Accent = class;
        let c = &self.tokens.color;
        let (fill, edge, text) = match status {
            Status::Active { is_checked: true } => (c.accent, c.accent, c.accent_strong),
            Status::Hovered { is_checked: true } => {
                (c.accent_strong, c.accent_strong, c.accent_strong)
            }
            Status::Active { is_checked: false } => {
                (c.surface_sunken, c.frame_highlight, c.text_dim)
            }
            Status::Hovered { is_checked: false } => (c.surface_sunken, c.focus, c.text),
            Status::Disabled { is_checked: true } => {
                (c.text_disabled, c.text_disabled, c.text_disabled)
            }
            Status::Disabled { is_checked: false } => {
                (c.surface_sunken, c.text_disabled, c.text_disabled)
            }
        };
        Style {
            background: Background::Color(color(fill)),
            icon_color: color(c.on_accent),
            border: Border {
                color: color(edge),
                width: self.tokens.border.hairline.0,
                radius: self.tokens.radius.sm.0.into(),
            },
            text_color: Some(color(text)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn checking_fills_with_the_accent_and_strengthens_the_label() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let style = |is_checked| {
                Catalog::style(
                    &theme,
                    &CheckboxClass::Accent,
                    Status::Active { is_checked },
                )
            };
            let (checked, unchecked) = (style(true), style(false));
            assert_eq!(checked.background, Background::Color(color(c.accent)));
            assert_eq!(checked.text_color, Some(color(c.accent_strong)));
            assert_eq!(
                unchecked.background,
                Background::Color(color(c.surface_sunken))
            );
            assert_eq!(unchecked.text_color, Some(color(c.text_dim)));
        }
    }
}
