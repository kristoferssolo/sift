//! Container classes
use crate::theme::{SiftTheme, color, shadow};
use iced::{
    Background,
    widget::container::{Catalog, Style},
};

/// The surface a container draws behind its content
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ContainerClass {
    /// No background, border or shadow
    #[default]
    Transparent,
    /// A floating overlay panel: flat surface and elevation, no frame
    Panel,
    /// A raised band inside a panel, such as alternate listing rows
    Raised,
    /// A recessed band inside a panel, such as the header
    Sunken,
}

impl Catalog for SiftTheme {
    type Class<'a> = ContainerClass;

    fn default<'a>() -> Self::Class<'a> {
        ContainerClass::default()
    }

    fn style(&self, class: &Self::Class<'_>) -> Style {
        let t = self.tokens;
        let base = Style::default();
        let fill = |token| Some(Background::Color(color(token)));
        match class {
            ContainerClass::Transparent => base,
            ContainerClass::Panel => Style {
                text_color: Some(color(t.color.text)),
                background: Some(Background::Color(
                    color(t.color.surface).scale_alpha(t.surface.alpha),
                )),
                shadow: shadow(t.elevation.overlay),
                ..base
            },
            ContainerClass::Raised => Style {
                background: fill(t.color.surface_raised),
                ..base
            },
            ContainerClass::Sunken => Style {
                background: fill(t.color.surface_sunken),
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
    fn panels_use_each_games_surface_and_elevation() {
        for theme in THEMES {
            let t = theme.tokens();
            let style = Catalog::style(&theme, &ContainerClass::Panel);
            let expected = color(t.color.surface).scale_alpha(t.surface.alpha);
            assert_eq!(style.background, Some(Background::Color(expected)));
            assert_eq!(style.shadow, shadow(t.elevation.overlay));
            assert!(
                style.border.width.abs() < f32::EPSILON,
                "panels have no frame"
            );
        }
    }

    #[test]
    fn transparent_draws_nothing() {
        let style = Catalog::style(&THEMES[1], &ContainerClass::Transparent);
        assert_eq!(style.background, None);
        assert!(style.border.width.abs() < f32::EPSILON);
    }
}
