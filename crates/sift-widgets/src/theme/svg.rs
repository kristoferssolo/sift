//! Svg classes: symbolic icons tinted like text

use iced::widget::{
    svg::{Catalog, Status, Style},
    text,
};

use crate::theme::{SiftTheme, TextClass};

/// Icons take the text class of the text beside them, so an icon and its
/// label always share a colour
impl Catalog for SiftTheme {
    type Class<'a> = TextClass;

    fn default<'a>() -> Self::Class<'a> {
        TextClass::Body
    }

    fn style(&self, class: &Self::Class<'_>, _status: Status) -> Style {
        Style {
            color: text::Catalog::style(self, class).color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{color, tests::THEMES};

    #[test]
    fn icons_match_their_text_class() {
        for theme in THEMES {
            let c = &theme.tokens().color;
            let style = Catalog::style(&theme, &TextClass::Positive, Status::Idle);
            assert_eq!(style.color, Some(color(c.positive)));
            let hovered = Catalog::style(&theme, &TextClass::Dim, Status::Hovered);
            assert_eq!(hovered.color, Some(color(c.text_dim)));
        }
    }
}
