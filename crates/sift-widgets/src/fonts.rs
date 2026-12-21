//! The bundled OFL fonts and the face each typographic role uses
//!
//! Marcellus SC (names, headings, labels) and EB Garamond (text and numerals)
//! are embedded from `assets/fonts`, each with its `OFL.txt`. A family name
//! or weight that matches no loaded face makes cosmic-text fall back
//! silently, so a test shapes text for every role and checks the face it
//! lands on.
use iced::{
    Font,
    advanced::graphics::text::font_system,
    font::{Family, Style, Weight},
};
use sift_theme::{FontStack, FontWeight, Tokens};
use std::borrow::Cow;

pub const MARCELLUS_SC: &[u8] =
    include_bytes!("../../../assets/fonts/marcellus-sc/MarcellusSC-Regular.ttf");
pub const EB_GARAMOND_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/eb-garamond/EBGaramond-Regular.otf");
pub const EB_GARAMOND_MEDIUM: &[u8] =
    include_bytes!("../../../assets/fonts/eb-garamond/EBGaramond-Medium.otf");
pub const EB_GARAMOND_SEMIBOLD: &[u8] =
    include_bytes!("../../../assets/fonts/eb-garamond/EBGaramond-SemiBold.otf");
pub const EB_GARAMOND_ITALIC: &[u8] =
    include_bytes!("../../../assets/fonts/eb-garamond/EBGaramond-Italic.otf");

/// Every bundled face, for `iced::application(..).font(..)`
pub const ALL: [&[u8]; 5] = [
    MARCELLUS_SC,
    EB_GARAMOND_REGULAR,
    EB_GARAMOND_MEDIUM,
    EB_GARAMOND_SEMIBOLD,
    EB_GARAMOND_ITALIC,
];

/// Loads every bundled face into iced's font system
///
/// Applications usually pass [`ALL`] to the iced builder instead; this is for
/// code that shapes text before the first window opens. Loading twice is a
/// no-op.
pub fn load() {
    if let Ok(mut system) = font_system().write() {
        for bytes in ALL {
            system.load_font(Cow::Borrowed(bytes));
        }
    }
}

/// A typographic role from the design tokens
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontRole {
    /// Item names
    Display,
    /// Panel titles and item bases
    Heading,
    /// Letter-spaced labels
    SmallCaps,
    Body,
    /// Mod tags, captions and the verdict note
    BodyItalic,
    Numeric,
    /// Emphasised values in mod lines and properties
    Value,
    /// The price estimate
    Price,
}

impl FontRole {
    pub const ALL: [Self; 8] = [
        Self::Display,
        Self::Heading,
        Self::SmallCaps,
        Self::Body,
        Self::BodyItalic,
        Self::Numeric,
        Self::Value,
        Self::Price,
    ];

    /// The iced font of this role
    #[must_use]
    pub fn font(self, tokens: &Tokens) -> Font {
        let ty = &tokens.typography;
        let regular = FontWeight(400);
        let (stack, weight, style) = match self {
            Self::Display => (ty.display_family, ty.display_weight, Style::Normal),
            Self::Heading => (ty.heading_family, ty.heading_weight, Style::Normal),
            Self::SmallCaps => (ty.smallcaps_family, regular, Style::Normal),
            Self::Body => (ty.body_family, regular, Style::Normal),
            Self::BodyItalic => (ty.body_family, regular, Style::Italic),
            Self::Numeric => (ty.numeric_family, regular, Style::Normal),
            Self::Value => (ty.body_family, ty.value_weight, Style::Normal),
            Self::Price => (ty.numeric_family, ty.price_weight, Style::Normal),
        };
        Font {
            family: family(stack),
            weight: weight_of(weight),
            style,
            ..Font::DEFAULT
        }
    }
}

/// The first family of a stack; the rest are CSS fallbacks for mocks
fn family(stack: FontStack) -> Family {
    stack
        .0
        .first()
        .map_or(Family::Serif, |name| Family::Name(name))
}

/// The iced weight of a CSS weight; tokens only use multiples of 100
const fn weight_of(weight: FontWeight) -> Weight {
    match weight.0 {
        100 => Weight::Thin,
        200 => Weight::ExtraLight,
        300 => Weight::Light,
        500 => Weight::Medium,
        600 => Weight::Semibold,
        700 => Weight::Bold,
        800 => Weight::ExtraBold,
        900 => Weight::Black,
        _ => Weight::Normal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::graphics::text::{
        cosmic_text::{Buffer, Metrics, Shaping, fontdb},
        to_attributes,
    };
    use sift_game::Game;

    /// The face each role must resolve to: family, weight and style
    const fn intended(role: FontRole) -> (&'static str, u16, fontdb::Style) {
        let (normal, italic) = (fontdb::Style::Normal, fontdb::Style::Italic);
        match role {
            FontRole::Display | FontRole::Heading | FontRole::SmallCaps => {
                ("Marcellus SC", 400, normal)
            }
            FontRole::Body | FontRole::Numeric => ("EB Garamond", 400, normal),
            FontRole::BodyItalic => ("EB Garamond", 400, italic),
            FontRole::Value => ("EB Garamond", 600, normal),
            FontRole::Price => ("EB Garamond", 500, normal),
        }
    }

    #[test]
    fn every_role_resolves_to_its_bundled_face() {
        load();
        let mut system = font_system().write().unwrap();
        let raw = system.raw();
        for game in [Game::Poe1, Game::Poe2] {
            let tokens = sift_theme::tokens(game);
            for role in FontRole::ALL {
                let attrs = to_attributes(role.font(tokens));
                let mut buffer = Buffer::new(raw, Metrics::new(16.0, 20.0));
                buffer.set_text(raw, "Gilded Reliquary 3.5", &attrs, Shaping::Advanced, None);
                buffer.shape_until_scroll(raw, false);
                let (family, weight, style) = intended(role);
                let faces: Vec<_> = buffer
                    .layout_runs()
                    .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.font_id))
                    .collect();
                assert!(!faces.is_empty(), "{role:?} shaped no glyphs");
                for id in faces {
                    let face = raw.db().face(id).unwrap();
                    let name = face.families.first().map(|(name, _)| name.as_str());
                    assert_eq!(name, Some(family), "{game:?} {role:?} fell back");
                    assert_eq!(face.weight.0, weight, "{game:?} {role:?} weight");
                    assert_eq!(face.style, style, "{game:?} {role:?} style");
                }
            }
        }
        drop(system);
    }
}
