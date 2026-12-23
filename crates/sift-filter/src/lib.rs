//! Lossless loot filter documents, verdicts and edits for Path of Exile 1 and 2
//!
//! [`Document::parse`] reads `.filter` text for one [`Game`](sift_game::Game) into a concrete
//! syntax tree that keeps comments, blank lines, indentation, unknown
//! keywords and line endings. Its `Display` implementation is the serializer:
//! an unedited document prints the input back byte for byte. Parsing never
//! fails; malformed lines stay verbatim and come back as [`Diagnostic`]s with
//! line and column numbers.
//!
//! [`Document::verdict`] finds the block that decides how the game shows a
//! parsed [`sift_item::Item`].
//!
//! ```
//! use sift_filter::{Context, Document, Verdict, Visibility};
//! use sift_game::Game;
//! use sift_item::{Language, parse};
//!
//! let text = "Show # currency\n  Class \"Currency\"\n  SetFontSize 40\n\nHide\n";
//! let filter = Document::parse(text, Game::Poe1);
//! assert_eq!(filter.to_string(), text);
//!
//! let item = parse(
//!     "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 7/20\n",
//!     Game::Poe1,
//!     Language::English,
//! )?;
//! let verdict = filter.verdict(&item, &Context::new(Game::Poe1))?;
//! assert_eq!(verdict.visibility(), Some(Visibility::Show));
//! assert_eq!(verdict.span().map(|span| (span.first, span.last)), Some((1, 3)));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Edits
//!
//! An [`Editor`] applies [`Edit`]s to a document and re-parses it. Edits
//! rewrite only the text they concern, so comments, spacing, line endings and
//! unknown keywords elsewhere keep their bytes. Every edit can be undone, and
//! [`Editor::diff`] lists the lines that differ from the saved filter.
//!
//! - [`Block::tiers`] reads the `$type->` and `$tier->` tags `FilterBlade`
//!   and `NeverSink` filters put on block headers. A base type moves between
//!   blocks with the same `$type` that list base types the same way.
//! - A block without a `BaseType` line would match every base, and the game
//!   rejects a line without names. So taking out a block's last base type is
//!   an error, or comments the block out when the caller asks for it with
//!   [`LastBase::CommentOut`]. `FilterBlade` writes disabled tiers the same
//!   way. A block that is commented out is no longer a tier to move to.
//! - The game accepts `Hide` only in normal filters and `Minimal` only in
//!   Ruthless ones, for both games. The text does not say which kind a filter
//!   is, so an edit refuses the one when another block uses the other.
//! - Setting a style value leaves one line for it in the block: an existing
//!   line is rewritten in place, repeated ones are deleted, and a new line
//!   goes after the block's last line, before a closing `Continue`. Deleting
//!   a line keeps its comment.
//! - A custom sound wins over an alert sound, so choosing an alert sound or
//!   silence also writes `CustomAlertSound "None"` when an earlier `Continue`
//!   block or an `Import` could supply a custom one.
//! - [`Edit::MoveBases`] moves several base types in one undo step. One move
//!   that does not fit refuses them all.
//! - An edit that changes nothing leaves no undo step.
//!
//! [`Verdict::label`] previews the label an item gets.
//!
//! ```
//! use sift_filter::{Applied, Document, Edit, Editor, LastBase};
//! use sift_game::Game;
//!
//! let text = concat!(
//!     "Show # $type->currency $tier->t1\n\tBaseType == \"Divine Orb\" \"Chaos Orb\"\n",
//!     "Show # $type->currency $tier->t2\n\tBaseType == \"Vaal Orb\"\n",
//! );
//! let mut editor = Editor::new(Document::parse(text, Game::Poe1));
//! let from = editor.document().blocks().next().ok_or("no block")?;
//! let tiers = from.tiers()?;
//! let edit = Edit::MoveBase {
//!     from: from.id(),
//!     to: tiers.last().ok_or("no tier")?.block.id(),
//!     base: "Chaos Orb".into(),
//!     last: LastBase::Refuse,
//! };
//! assert_eq!(editor.apply(&edit)?, Applied::Changed);
//! let diff = editor.diff();
//! assert_eq!(diff[1].added, ["\tBaseType == \"Vaal Orb\" \"Chaos Orb\"\n"]);
//! assert!(editor.undo());
//! assert_eq!(editor.document().text(), text);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Matching rules
//!
//! The public reference at `pathofexile.com/item-filter/about` lists the
//! keywords but leaves several rules open; Sift reads them as follows.
//!
//! - Keywords and `True`, `False` and rarity names match ASCII
//!   case-insensitively. Names in `Class`, `BaseType` and `HasExplicitMod`
//!   match case-sensitively: `=` (or no operator) as a substring, `==` as the
//!   whole value, `!` and `!=` as "no listed name is a substring".
//! - Currency, gems and divination cards have `Normal` rarity.
//! - `Sockets` and `SocketGroup` letters are minimum counts per colour. The
//!   reference defines them only with `>=`; with `<`, `<=`, `>` or `==` the
//!   condition is unknown.
//! - Without a `Quality` or `Stack Size` line the item has quality 0 and
//!   stack size 1; without a `Sockets` line it has no sockets.
//!   [`Context::with_stack_size`] asks about another stack, and
//!   [`Document::stack_sizes`] lists the ones that rules tell apart.
//! - `BaseType` comes from the base line of identified rare and unique items,
//!   or else from the name. With [`BaseTypes`] (game data), a name counts once
//!   it, or the name without a `Superior ` style prefix or a `(Tier 16)` style
//!   suffix, is a known base; magic names resolve to the longest base name
//!   they contain. Without game data, only undecorated names of currency,
//!   gems, cards, unidentified items and normal items without quality count.
//! - `HasInfluence` reads the Shaper, Elder and conqueror influences; eldritch
//!   items have their own conditions.
//!
//! # Conditions the item cannot answer
//!
//! These make a block's outcome unknown unless another of its conditions is
//! false, or [`Context::with_plain_item`] rules the property out:
//!
//! - Always: `AlternateQuality`, `AlwaysShow`, `AnyEnchantment`,
//!   `ArchnemesisMod`, `BaseArmour`, `BaseDefencePercentile`,
//!   `BaseEnergyShield`, `BaseEvasion`, `BaseWard`, `BlightedMap`,
//!   `CorruptedMods`, `DropLevel`, `ElderMap`, `EnchantmentPassiveNode`,
//!   `EnchantmentPassiveNum`, `Exceptional`, `Fated`, `Foulborn`,
//!   `HasCruciblePassiveTree`, `HasEaterOfWorldsImplicit`, `HasEnchantment`,
//!   `HasSearingExarchImplicit`, `HasVaalUniqueMod`, `Height`, `Imbued`,
//!   `IsVaalUnique`, `MemoryStrands`, `MirageMap`, `Replica`, `Scourged`,
//!   `ShapedMap`, `TransfiguredGem`, `UberBlightedMap`, `Vestigial`, `Width`,
//!   `ZanaMemory`, and keywords neither game's list knows.
//! - When the item omits the value: `AreaLevel` (unless the [`Context`] has
//!   it), `ItemLevel`, `GemLevel`, `MapTier`, `WaystoneTier`,
//!   `UnidentifiedItemTier`, `Class`, `BaseType` (see above) and `Rarity`
//!   (quest items and rarities the parser does not know).
//! - `HasExplicitMod`: unless the item is identified and either an advanced
//!   copy whose explicit modifier headers all carry names, or has no
//!   modifiers.
//!
//! Lines that failed validation are unknown too, and so is an `Import`: the
//! matcher does not read other files.

mod diagnostic;
mod edit;
mod keyword;
mod matcher;
mod syntax;
mod value;

use sift_item::Influence;

pub use crate::{
    diagnostic::{Diagnostic, DiagnosticKind, EncodingError, Severity},
    edit::{
        AlertSound, Applied, BaseLineError, BaseMove, Beam, Color, CustomSound, Edit, EditError,
        Editor, EffectColor, FontSize, Hunk, IconShape, IconSize, LabelStyle, LastBase,
        MinimapIcon, Property, Setting, Sound, SoundFile, SoundId, Tier, TierError, TierTag,
        ValueError, Volume,
    },
    keyword::{Action, Condition, Keyword, ValueKind, Visibility},
    matcher::{BaseTypes, Context, GameMismatch, Undecided, Verdict},
    syntax::{
        Block, BlockId, Document, Import, Line, LineEnding, LineKind, LineSpan, Rule, Span,
        Statement, Token, TokenKind,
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

    fn has_colours(&self) -> bool {
        self.colours.iter().any(|&c| c > 0)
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
