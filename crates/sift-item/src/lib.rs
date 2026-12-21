//! Item model and clipboard text parser for Path of Exile 1 and 2
//!
//! [`parse()`] turns the text the game puts on the clipboard (basic Ctrl+C or
//! advanced Ctrl+Alt+C) into an [`Item`]. The item keeps every section in its
//! original order as a typed [`Section`]; sections no parser recognises stay
//! verbatim as [`Section::Text`], so nothing is dropped.
//!
//! [`Item`]'s `Display` implementation is the canonical serializer. For any
//! input that parses, serializing reproduces the normalized input exactly
//! (see [`parse()`]), so `parse(item.to_string())` returns an equal item.
//!
//! ```
//! use sift_game::Game;
//! use sift_item::{Language, Rarity, parse};
//!
//! let text = "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 7/20\n";
//! let item = parse(text, Game::Poe1, Language::English)?;
//! assert_eq!(item.rarity(), Some(&Rarity::Currency));
//! assert_eq!(item.stack_size().map(|s| s.current), Some(7));
//! assert_eq!(item.to_string(), text);
//! # Ok::<(), sift_item::ParseError>(())
//! ```

mod error;
mod flag;
mod item;
mod labels;
mod modifier;
mod parse;
mod property;
mod render;
mod section;
mod sockets;

pub use crate::{
    error::ParseError,
    flag::{Flag, Influence},
    item::{CopyMode, Item, Rarity, StackSize},
    labels::Language,
    modifier::{
        Affix, Annotation, ModHeader, ModLine, ModSource, Modifier, Roll, TagSeparator, Tier,
    },
    parse::{MAX_INPUT_BYTES, parse},
    property::{Property, Requirement, Requirements},
    section::Section,
    sockets::{Socket, Sockets},
};

/// Client strings of one language; tables live in the `labels` module
///
/// Crate-internal items shared across modules sit at the crate root: inside a
/// private module, `unreachable_pub` and `clippy::redundant_pub_crate` reject
/// both `pub` and `pub(crate)`.
struct Labels {
    item_class: &'static str,
    rarity: &'static str,
    rarities: [(&'static str, Rarity); 8],
    unusable: &'static str,
    requirements: &'static str,
    requires: &'static str,
    sockets: &'static str,
    note: &'static str,
    flags: [(&'static str, Flag); 18],
    /// Text around the tier of `Unidentified (Tier 4)`
    unidentified_tier: (&'static str, &'static str),
    /// Basic copy suffixes, checked in order
    annotations: [(&'static str, Annotation); 8],
    unscalable: &'static str,
    item_level: &'static str,
    quality: &'static str,
    stack_size: &'static str,
    gem_level: &'static str,
    map_tiers: [&'static str; 2],
    /// Text around the tier in a base name such as `Waystone (Tier 15)`
    name_tier: (&'static str, &'static str),
    level: &'static str,
    strength: [&'static str; 2],
    dexterity: [&'static str; 2],
    intelligence: [&'static str; 2],
}

/// Read a whole number printed without sign or leading zeros (crate root for
/// the same reason as [`Labels`])
///
/// Typed values must print back exactly as parsed, so `04` or `+4` stay text.
fn canonical_u32(text: &str) -> Option<u32> {
    let canonical = match text.as_bytes() {
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    canonical.then(|| text.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_numbers_only() {
        assert_eq!(canonical_u32("0"), Some(0));
        assert_eq!(canonical_u32("4294967295"), Some(u32::MAX));
        for text in ["", "00", "04", "+4", "-1", "4294967296", "1 "] {
            assert_eq!(canonical_u32(text), None, "{text:?}");
        }
    }
}
