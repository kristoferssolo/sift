//! Container classes
use crate::theme::{SiftTheme, color, shadow};
use iced::{
    Background, Border,
    widget::container::{Catalog, Style},
};

/// The surface a container draws behind its content
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ContainerClass {
    /// No background, border or shadow
    #[default]
    Transparent,
    /// A floating overlay panel: translucent surface, frame hairline, elevation
    Panel,
    /// A raised section inside a panel
    Raised,
    /// A recessed well inside a panel
    Sunken,
}

impl Catalog for SiftTheme {
    type Class<'a> = ContainerClass;

    fn default<'a>() -> Self::Class<'a> {
        ContainerClass::default()
    }

    fn style(&self, class: &Self::Class<'_>) -> Style {
        let t = self.tokens;
        let frame = Border {
            color: color(t.color.frame),
            width: t.border.hairline.0,
            radius: t.radius.none.0.into(),
        };
        let base = Style::default();
        match class {
            ContainerClass::Transparent => base,
            ContainerClass::Panel => Style {
                text_color: Some(color(t.color.text)),
                background: Some(Background::Color(
                    color(t.color.surface).scale_alpha(t.surface.alpha),
                )),
                border: frame,
                shadow: shadow(t.elevation.overlay),
                ..base
            },
            ContainerClass::Raised => Style {
                background: Some(Background::Color(color(t.color.surface_raised))),
                border: frame,
                ..base
            },
            ContainerClass::Sunken => Style {
                background: Some(Background::Color(color(t.color.surface_sunken))),
                ..base
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn panels_use_each_games_surface_alpha() {
        for theme in THEMES {
            let style = Catalog::style(&theme, &ContainerClass::Panel);
            let Some(Background::Color(background)) = style.background else {
                panic!("panel has no solid background");
            };
            assert!((background.a - theme.tokens().surface.alpha).abs() < f32::EPSILON);
            assert_eq!(style.shadow, shadow(theme.tokens().elevation.overlay));
        }
    }

    #[test]
    fn transparent_draws_nothing() {
        let style = Catalog::style(&THEMES[1], &ContainerClass::Transparent);
        assert_eq!(style.background, None);
        assert!(style.border.width.abs() < f32::EPSILON);
    }
}
