//! Scrollable class: a thin scroller in the frame colour without a rail
use iced::{
    Background, Border, Shadow,
    widget::{
        container,
        scrollable::{AutoScroll, Catalog, Rail, Scroller, Status, Style},
    },
};

use crate::theme::{SiftTheme, color};

/// The one look of every scrollable
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ScrollableClass;

impl Catalog for SiftTheme {
    type Class<'a> = ScrollableClass;

    fn default<'a>() -> Self::Class<'a> {
        ScrollableClass
    }

    fn style(&self, _class: &Self::Class<'_>, status: Status) -> Style {
        let c = &self.tokens.color;
        let held = matches!(
            status,
            Status::Hovered {
                is_vertical_scrollbar_hovered: true,
                ..
            } | Status::Dragged { .. }
        );
        let scroller = if held { c.text_disabled } else { c.frame };
        let border = Border {
            radius: self.tokens.radius.round.0.into(),
            ..Border::default()
        };
        let rail = Rail {
            background: None,
            border,
            scroller: Scroller {
                background: Background::Color(color(scroller)),
                border,
            },
        };
        Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: AutoScroll {
                background: Background::Color(color(c.surface_raised)),
                border,
                shadow: Shadow::default(),
                icon: color(c.text_dim),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn the_scroller_stands_out_only_while_held() {
        for theme in THEMES {
            let scroller = |hovered| {
                let status = Status::Hovered {
                    is_horizontal_scrollbar_hovered: false,
                    is_vertical_scrollbar_hovered: hovered,
                    is_horizontal_scrollbar_disabled: true,
                    is_vertical_scrollbar_disabled: false,
                };
                let style = Catalog::style(&theme, &ScrollableClass, status);
                style.vertical_rail.scroller.background
            };
            let c = &theme.tokens().color;
            let fill = |token: sift_theme::Color| Background::Color(color(token));
            assert_eq!(scroller(false), fill(c.frame));
            assert_eq!(scroller(true), fill(c.text_disabled));
        }
    }
}
