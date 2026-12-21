//! Lossless loot filter documents for Path of Exile 1 and 2
//!
//! [`Document::parse`] reads `.filter` text for one [`Game`](sift_game::Game)
//! into a concrete syntax tree that keeps comments, blank lines, indentation,
//! unknown keywords and line endings. Its `Display` implementation is the
//! serializer: an unedited document prints the input back byte for byte.
//! Parsing never fails; malformed lines stay verbatim and come back as
//! [`Diagnostic`]s with line and column numbers.
//!
//! ```
//! use sift_filter::{Document, Visibility};
//! use sift_game::Game;
//!
//! let text = "Show # currency\n  Class \"Currency\"\n  SetFontSize 40\n\nHide\n";
//! let filter = Document::parse(text, Game::Poe1);
//! assert_eq!(filter.to_string(), text);
//! let block = filter.blocks().next().unwrap();
//! assert_eq!(block.visibility(), Visibility::Show);
//! assert_eq!((block.span().first, block.span().last), (1, 3));
//! ```

mod diagnostic;
mod keyword;
mod syntax;
mod value;

use sift_item::Influence;

pub use crate::{
    diagnostic::{Diagnostic, DiagnosticKind, EncodingError, Severity},
    keyword::{Action, Condition, Keyword, ValueKind, Visibility},
    syntax::{
        Block, Document, Import, Line, LineEnding, LineKind, LineSpan, Rule, Span, Statement,
        Token, TokenKind,
    },
    value::Operator,
};

// Values shared by validation and matching sit at the crate root: inside a
// private module, `unreachable_pub` and `clippy::redundant_pub_crate` reject
// both `pub` and `pub(crate)`

/// A whole number on a condition line
fn number(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

const fn boolean(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("True") {
        Some(true)
    } else if text.eq_ignore_ascii_case("False") {
        Some(false)
    } else {
        None
    }
}

/// Filter rarity, ordered `Normal < Magic < Rare < Unique`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum FilterRarity {
    Normal,
    Magic,
    Rare,
    Unique,
}

impl FilterRarity {
    fn parse(text: &str) -> Option<Self> {
        [
            ("Normal", Self::Normal),
            ("Magic", Self::Magic),
            ("Rare", Self::Rare),
            ("Unique", Self::Unique),
        ]
        .into_iter()
        .find_map(|(name, rarity)| name.eq_ignore_ascii_case(text).then_some(rarity))
    }
}

/// `HasInfluence` value
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InfluenceValue {
    Named(Influence),
    /// `None`: the item has no influence
    Without,
}

impl InfluenceValue {
    fn parse(text: &str) -> Option<Self> {
        [
            ("Shaper", Self::Named(Influence::Shaper)),
            ("Elder", Self::Named(Influence::Elder)),
            ("Crusader", Self::Named(Influence::Crusader)),
            ("Redeemer", Self::Named(Influence::Redeemer)),
            ("Hunter", Self::Named(Influence::Hunter)),
            ("Warlord", Self::Named(Influence::Warlord)),
            ("None", Self::Without),
        ]
        .into_iter()
        .find_map(|(name, value)| name.eq_ignore_ascii_case(text).then_some(value))
    }
}

/// `5GGG`: an optional socket count, then minimum counts per colour letter
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct SocketSpec {
    count: Option<u32>,
    /// Red, green, blue, abyss, delve and white letters, in that order
    colours: [u32; 6],
}

const SOCKET_LETTERS: &[u8; 6] = b"RGBADW";

impl SocketSpec {
    fn parse(text: &str) -> Option<Self> {
        let split = text
            .bytes()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(text.len());
        let (digits, letters) = text.split_at_checked(split)?;
        let count = match digits {
            "" => None,
            digits => Some(number(digits)?),
        };
        let mut colours = [0_u32; 6];
        for letter in letters.bytes() {
            let slot = SOCKET_LETTERS
                .iter()
                .position(|l| l.eq_ignore_ascii_case(&letter))
                .and_then(|i| colours.get_mut(i))?;
            *slot = slot.checked_add(1)?;
        }
        (count.is_some() || !letters.is_empty()).then_some(Self { count, colours })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_specs_read_counts_and_letters() {
        let spec = SocketSpec::parse("5GGG").unwrap();
        assert_eq!(spec.count, Some(5));
        assert_eq!(spec.colours, [0, 3, 0, 0, 0, 0]);
        assert_eq!(SocketSpec::parse("RGB").unwrap().count, None);
        for text in ["", "5X", "G5", "-1"] {
            assert_eq!(SocketSpec::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn numbers_are_plain_digits() {
        assert_eq!(number("75"), Some(75));
        for text in ["", "+5", "-1", "1.5", "99999999999"] {
            assert_eq!(number(text), None, "{text:?}");
        }
    }
}
