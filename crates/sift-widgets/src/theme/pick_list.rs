//! Pick list and menu classes: a raised control over a sunken menu
use iced::{
    Background, Border,
    overlay::menu,
    widget::pick_list::{Catalog, Status, Style},
};

use crate::theme::{SiftTheme, color, shadow};

/// The one look of every pick list
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PickListClass;

/// The one look of every menu
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MenuClass;

impl Catalog for SiftTheme {
    type Class<'a> = PickListClass;

    fn default<'a>() -> <Self as Catalog>::Class<'a> {
        PickListClass
    }

    fn style(&self, _class: &<Self as Catalog>::Class<'_>, status: Status) -> Style {
        let c = &self.tokens.color;
        let background = match status {
            Status::Active => c.surface_raised,
            Status::Hovered | Status::Opened { .. } => c.frame,
        };
        Style {
            text_color: color(c.text),
            placeholder_color: color(c.text_dim),
            handle_color: color(c.text),
            background: Background::Color(color(background)),
            border: Border {
                radius: self.tokens.radius.md.0.into(),
                ..Border::default()
            },
        }
    }
}

impl menu::Catalog for SiftTheme {
    type Class<'a> = MenuClass;

    fn default<'a>() -> <Self as menu::Catalog>::Class<'a> {
        MenuClass
    }

    fn style(&self, _class: &<Self as menu::Catalog>::Class<'_>) -> menu::Style {
        let t = self.tokens;
        let c = &t.color;
        menu::Style {
            background: Background::Color(color(c.surface_sunken)),
            border: Border {
                color: color(c.frame),
                width: t.border.hairline.0,
                radius: t.radius.md.0.into(),
            },
            text_color: color(c.text),
            selected_text_color: color(c.text),
            selected_background: Background::Color(color(c.frame)),
            shadow: shadow(t.elevation.overlay),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn a_pick_list_looks_like_a_secondary_button() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let fill = |status| Catalog::style(&theme, &PickListClass, status).background;
            let token = |token: sift_theme::Color| Background::Color(color(token));
            assert_eq!(fill(Status::Active), token(c.surface_raised));
            assert_eq!(fill(Status::Hovered), token(c.frame));
        }
    }
}
