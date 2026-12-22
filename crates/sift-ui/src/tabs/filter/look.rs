//! How a label looks on the ground, with the game's defaults for what the
//! filter leaves open

use sift_filter::{Color, FontSize, LabelStyle, Setting};
use sift_theme::Tokens;
use sift_widgets::theme::TextClass;

/// The game's font size for a label without one
const DEFAULT_SIZE: u8 = 32;
const DEFAULT_BACKGROUND: Color = Color::rgb(0, 0, 0).with_alpha(240);
const NO_BORDER: Color = Color::rgb(0, 0, 0).with_alpha(0);

/// A label as the preview draws it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) text: Color,
    pub(super) border: Color,
    pub(super) background: Color,
    pub(super) size: u8,
}

impl Look {
    /// `rarity` is the colour the game gives the text by itself
    pub(super) fn new(style: &LabelStyle, tokens: &Tokens, rarity: TextClass) -> Self {
        let plain = match rarity {
            TextClass::Rarity(rarity) => tokens.rarity.get(rarity),
            _ => tokens.color.text,
        };
        let plain = Color::rgb(plain.r, plain.g, plain.b).with_alpha(plain.a);
        Self {
            text: style.text.unwrap_or(plain),
            border: style.border.unwrap_or(NO_BORDER),
            background: style.background.unwrap_or(DEFAULT_BACKGROUND),
            size: style.font_size.map_or(DEFAULT_SIZE, FontSize::get),
        }
    }
}

/// A filter colour as the theme's colour type
pub(super) fn paint(color: Color) -> sift_theme::Color {
    let Color {
        red,
        green,
        blue,
        alpha,
    } = color;
    sift_theme::Color::rgba(red, green, blue, alpha.unwrap_or(u8::MAX))
}

/// One of a label's colours
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Text,
    Border,
    Background,
}

impl Paint {
    pub const ALL: [Self; 3] = [Self::Text, Self::Border, Self::Background];

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Border => "Border",
            Self::Background => "Background",
        }
    }

    pub(super) const fn of(self, look: &Look) -> Color {
        match self {
            Self::Text => look.text,
            Self::Border => look.border,
            Self::Background => look.background,
        }
    }

    pub(super) const fn setting(self, color: Color) -> Setting {
        match self {
            Self::Text => Setting::TextColor(color),
            Self::Border => Setting::BorderColor(color),
            Self::Background => Setting::BackgroundColor(color),
        }
    }
}

/// A part of a colour that has its own slider
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Channel {
    Red,
    Green,
    Blue,
    Opacity,
}

impl Channel {
    pub(super) const ALL: [Self; 4] = [Self::Red, Self::Green, Self::Blue, Self::Opacity];

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Opacity => "Opacity",
        }
    }

    pub(super) fn of(self, color: Color) -> u8 {
        match self {
            Self::Red => color.red,
            Self::Green => color.green,
            Self::Blue => color.blue,
            Self::Opacity => color.alpha.unwrap_or(u8::MAX),
        }
    }

    /// `color` with this channel at `value`
    ///
    /// Mixing an invisible colour, such as the border a rule does not set,
    /// makes it opaque: otherwise the sliders would seem to do nothing.
    pub(super) const fn set(self, color: Color, value: u8) -> Color {
        let mixed = match color.alpha {
            Some(0) => color.with_alpha(u8::MAX),
            _ => color,
        };
        match self {
            Self::Red => Color {
                red: value,
                ..mixed
            },
            Self::Green => Color {
                green: value,
                ..mixed
            },
            Self::Blue => Color {
                blue: value,
                ..mixed
            },
            Self::Opacity => color.with_alpha(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use sift_filter::Document;
    use sift_game::Game;
    use sift_theme::Rarity;

    use super::*;

    fn look(actions: &str) -> Look {
        let document = Document::parse(format!("Show\n{actions}"), Game::Poe1);
        let style = document.blocks().next().unwrap().label();
        let rare = TextClass::Rarity(Rarity::Rare);
        Look::new(&style, sift_theme::tokens(Game::Poe1), rare)
    }

    #[test]
    fn a_rule_without_style_leaves_the_games_label() {
        let look = look("");
        assert_eq!(look.size, DEFAULT_SIZE);
        assert_eq!(look.background, DEFAULT_BACKGROUND);
        assert_eq!(paint(look.border).a, 0);
        let rare = sift_theme::tokens(Game::Poe1).rarity.get(Rarity::Rare);
        assert_eq!(paint(look.text), rare);
    }

    #[test]
    fn each_colour_and_channel_changes_only_itself() {
        let start = look("SetTextColor 1 2 3\nSetBorderColor 4 5 6\nSetBackgroundColor 7 8 9");
        let colors: Vec<_> = Paint::ALL.iter().map(|part| part.of(&start).red).collect();
        assert_eq!(colors, [1, 4, 7]);
        for channel in Channel::ALL {
            let changed = channel.set(start.text, 200);
            for other in Channel::ALL {
                let expected = if other == channel {
                    200
                } else {
                    other.of(start.text)
                };
                assert_eq!(other.of(changed), expected, "{channel:?} {other:?}");
            }
        }
    }

    #[test]
    fn mixing_an_invisible_border_shows_it() {
        let border = look("").border;
        assert_eq!(Channel::Opacity.of(Channel::Red.set(border, 9)), 255);
        assert_eq!(Channel::Opacity.of(Channel::Opacity.set(border, 9)), 9);
    }
}
