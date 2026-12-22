//! Text classes
use crate::theme::{SiftTheme, color};
use iced::widget::text::{Catalog, Style};
use sift_theme::{ModKind, Rarity};

/// The semantic role of a run of text
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextClass {
    /// Inherits the colour of the enclosing container
    #[default]
    Inherit,
    Body,
    Dim,
    Disabled,
    Accent,
    /// The strongest accent, as on included mod lines
    AccentStrong,
    /// Text and icons on the accent fill
    OnAccent,
    Positive,
    Negative,
    Warning,
    Rarity(Rarity),
    Mod(ModKind),
    /// A colour from outside the theme, such as a loot label's
    Custom(sift_theme::Color),
}

impl Catalog for SiftTheme {
    type Class<'a> = TextClass;

    fn default<'a>() -> Self::Class<'a> {
        TextClass::default()
    }

    fn style(&self, class: &Self::Class<'_>) -> Style {
        let c = &self.tokens.color;
        let token = match *class {
            TextClass::Inherit => None,
            TextClass::Body => Some(c.text),
            TextClass::Dim => Some(c.text_dim),
            TextClass::Disabled => Some(c.text_disabled),
            TextClass::Accent => Some(c.accent),
            TextClass::AccentStrong => Some(c.accent_strong),
            TextClass::OnAccent => Some(c.on_accent),
            TextClass::Positive => Some(c.positive),
            TextClass::Negative => Some(c.negative),
            TextClass::Warning => Some(c.warning),
            TextClass::Rarity(rarity) => Some(self.tokens.rarity.get(rarity)),
            TextClass::Mod(kind) => Some(self.tokens.mods.get(kind)),
            TextClass::Custom(custom) => Some(custom),
        };
        Style {
            color: token.map(color),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::THEMES;

    #[test]
    fn rarity_and_mod_classes_follow_each_games_tokens() {
        for theme in THEMES {
            let tokens = theme.tokens();
            for rarity in Rarity::ALL {
                let style = Catalog::style(&theme, &TextClass::Rarity(rarity));
                assert_eq!(style.color, Some(color(tokens.rarity.get(rarity))));
            }
            for kind in ModKind::ALL {
                let style = Catalog::style(&theme, &TextClass::Mod(kind));
                assert_eq!(style.color, Some(color(tokens.mods.get(kind))));
            }
        }
    }

    #[test]
    fn default_class_inherits_the_container_colour() {
        let class = <SiftTheme as Catalog>::default();
        assert_eq!(Catalog::style(&THEMES[0], &class).color, None);
    }
}
