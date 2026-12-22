//! Container classes
use crate::theme::{SiftTheme, color, mix, shadow};
use iced::{
    Background, Border,
    widget::container::{Catalog, Style},
};
use sift_theme::Px;

/// The surface a container draws behind its content
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ContainerClass {
    /// No background, border or shadow
    #[default]
    Transparent,
    /// A floating overlay panel: flat surface and elevation, no frame
    Panel,
    /// The tabbed window: a panel with a hairline edge and round corners
    Window,
    /// A raised band inside a panel, such as the item's name
    Raised,
    /// A recessed band inside a panel, such as an open listing's details
    Sunken,
    /// A recessed box with round corners, such as the mod list
    Well,
    /// A raised box with round corners, such as a filter rule's conditions
    Card,
    /// A loot label in the colours a filter gives it
    Loot {
        background: sift_theme::Color,
        border: sift_theme::Color,
    },
    /// A sample of one colour, with a hairline edge
    Swatch(sift_theme::Color),
    /// Every second row of a list, a trace lighter than the panel
    Stripe,
    /// The light plate behind the logo
    Logo,
}

/// How far a striped row is from the panel to the strongest accent
///
/// Mixed here rather than drawn translucent, because the renderer blends in
/// linear light, where this little white already reads as a bright grey
const STRIPE: f32 = 0.03;

fn rounded(radius: Px) -> Border {
    Border {
        radius: radius.0.into(),
        ..Border::default()
    }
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
            ContainerClass::Window => Style {
                border: Border {
                    color: color(t.color.frame),
                    width: t.border.hairline.0,
                    radius: t.radius.lg.0.into(),
                },
                ..Catalog::style(self, &ContainerClass::Panel)
            },
            ContainerClass::Well => Style {
                background: fill(t.color.surface_sunken),
                border: rounded(t.radius.md),
                ..base
            },
            ContainerClass::Stripe => Style {
                background: Some(Background::Color(mix(
                    color(t.color.surface),
                    color(t.color.accent_strong),
                    STRIPE,
                ))),
                ..base
            },
            ContainerClass::Logo => Style {
                background: fill(t.logo.backdrop),
                border: rounded(t.radius.md),
                ..base
            },
            ContainerClass::Raised => Style {
                background: fill(t.color.surface_raised),
                ..base
            },
            ContainerClass::Card => Style {
                background: fill(t.color.surface_raised),
                border: rounded(t.radius.md),
                ..base
            },
            ContainerClass::Loot { background, border } => Style {
                background: fill(*background),
                border: Border {
                    color: color(*border),
                    width: t.focus.width.0,
                    ..Border::default()
                },
                ..base
            },
            ContainerClass::Swatch(sample) => Style {
                background: fill(*sample),
                border: Border {
                    color: color(t.color.frame_highlight),
                    width: t.border.hairline.0,
                    radius: t.radius.sm.0.into(),
                },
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
