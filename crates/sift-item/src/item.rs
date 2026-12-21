use sift_game::Game;

use crate::{
    Labels, canonical_u32,
    flag::{Flag, Influence},
    labels::Language,
    modifier::Modifier,
    property::{Property, Requirement, Requirements},
    section::Section,
    sockets::Sockets,
};

/// Rarity line of the name plate
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Gem,
    Currency,
    DivinationCard,
    Quest,
    /// A rarity this client language does not name yet, kept verbatim
    Other(String),
}

/// Which clipboard copy produced the text
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyMode {
    /// Ctrl+C: modifier lines carry suffixes such as `(implicit)` only
    Basic,
    /// Ctrl+Alt+C: modifier groups start with `{ ... }` headers
    Advanced,
    /// The item has no modifier lines, so both copies look the same
    Indistinguishable,
}

/// `Stack Size: 7/20`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StackSize {
    pub current: u32,
    pub max: u32,
}

/// A parsed item
///
/// Built only by [`crate::parse()`]; its `Display` output is the canonical
/// clipboard text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub(crate) game: Game,
    pub(crate) language: Language,
    pub(crate) class: Option<String>,
    pub(crate) rarity: Option<Rarity>,
    pub(crate) unusable: bool,
    pub(crate) name: String,
    pub(crate) base: Option<String>,
    pub(crate) sections: Vec<Section>,
}

impl Item {
    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    #[must_use]
    pub const fn language(&self) -> Language {
        self.language
    }

    pub(crate) const fn labels(&self) -> &'static Labels {
        self.language.labels()
    }

    /// `Item Class:` value; `PoE2` meta gems and some `PoE1` items omit it
    #[must_use]
    pub fn class(&self) -> Option<&str> {
        self.class.as_deref()
    }

    /// `Rarity:` value; some `PoE1` 3.30 items omit it
    #[must_use]
    pub const fn rarity(&self) -> Option<&Rarity> {
        self.rarity.as_ref()
    }

    /// Whether the client marked the item as unusable for this character
    #[must_use]
    pub const fn is_unusable(&self) -> bool {
        self.unusable
    }

    /// First name plate line: the full display name
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Second name plate line of identified rare and unique items
    #[must_use]
    pub fn base(&self) -> Option<&str> {
        self.base.as_deref()
    }

    /// Every section after the name plate, in clipboard order
    #[must_use]
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Lines of every properties section
    pub fn properties(&self) -> impl Iterator<Item = &Property> {
        self.sections.iter().flat_map(|section| match section {
            Section::Properties(lines) => lines.as_slice(),
            _ => &[],
        })
    }

    /// Value of the first property with this label
    #[must_use]
    pub fn property(&self, name: &str) -> Option<&str> {
        self.properties()
            .find(|p| p.name() == Some(name))
            .map(Property::value)
    }

    #[must_use]
    pub fn item_level(&self) -> Option<u32> {
        self.property(self.labels().item_level)
            .and_then(Property::leading_u32)
    }

    /// Quality in percent, from `Quality: +20% (augmented)`
    #[must_use]
    pub fn quality(&self) -> Option<u32> {
        self.property(self.labels().quality)
            .and_then(|value| Property::leading_u32(value.strip_prefix('+').unwrap_or(value)))
    }

    /// Gem level, from `Level: 20 (Max)`
    #[must_use]
    pub fn gem_level(&self) -> Option<u32> {
        self.property(self.labels().gem_level)
            .and_then(Property::leading_u32)
    }

    #[must_use]
    pub fn stack_size(&self) -> Option<StackSize> {
        let value = self.property(self.labels().stack_size)?;
        let (current, max) = value.split_once('/')?;
        Some(StackSize {
            current: thousands(current)?,
            max: thousands(max)?,
        })
    }

    /// Map or waystone tier from a property or a `(Tier 15)` base name
    #[must_use]
    pub fn map_tier(&self) -> Option<u32> {
        let labels = self.labels();
        let (open, close) = labels.name_tier;
        labels
            .map_tiers
            .iter()
            .find_map(|label| self.property(label).and_then(Property::leading_u32))
            .or_else(|| {
                self.base.iter().chain([&self.name]).find_map(|name| {
                    let (_, tier) = name.strip_suffix(close)?.rsplit_once(open)?;
                    canonical_u32(tier)
                })
            })
    }

    #[must_use]
    pub fn requirements(&self) -> Option<&Requirements> {
        self.sections.iter().find_map(|section| match section {
            Section::Requirements(requirements) => Some(requirements),
            _ => None,
        })
    }

    /// Required level or attribute, from either requirements format
    #[must_use]
    pub fn requirement(&self, kind: Requirement) -> Option<u32> {
        self.requirements()?.value(kind, self.labels())
    }

    #[must_use]
    pub fn sockets(&self) -> Option<&Sockets> {
        self.sections.iter().find_map(|section| match section {
            Section::Sockets(sockets) => Some(sockets),
            _ => None,
        })
    }

    /// Modifier groups of every modifier section, in clipboard order
    pub fn modifiers(&self) -> impl Iterator<Item = &Modifier> {
        self.sections.iter().flat_map(|section| match section {
            Section::Modifiers(modifiers) => modifiers.as_slice(),
            _ => &[],
        })
    }

    pub fn flags(&self) -> impl Iterator<Item = Flag> + '_ {
        self.sections
            .iter()
            .flat_map(|section| match section {
                Section::Flags(flags) => flags.as_slice(),
                _ => &[],
            })
            .copied()
    }

    pub fn influences(&self) -> impl Iterator<Item = Influence> + '_ {
        self.flags().filter_map(|flag| match flag {
            Flag::Influence(influence) => Some(influence),
            _ => None,
        })
    }

    #[must_use]
    pub fn is_corrupted(&self) -> bool {
        self.flags().any(Flag::is_corruption)
    }

    #[must_use]
    pub fn is_mirrored(&self) -> bool {
        self.flags().any(|flag| flag == Flag::Mirrored)
    }

    #[must_use]
    pub fn is_unidentified(&self) -> bool {
        self.flags()
            .any(|flag| matches!(flag, Flag::Unidentified | Flag::UnidentifiedTier(_)))
    }

    /// `Note:` text, usually a price
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.sections.iter().find_map(|section| match section {
            Section::Note(note) => Some(note.as_str()),
            _ => None,
        })
    }

    /// Detect the copy mode from modifier headers
    #[must_use]
    pub fn copy_mode(&self) -> CopyMode {
        let mut modifiers = self.modifiers().peekable();
        if modifiers.peek().is_none() {
            return CopyMode::Indistinguishable;
        }
        if modifiers.any(|m| m.header().is_some()) {
            CopyMode::Advanced
        } else {
            CopyMode::Basic
        }
    }
}

/// Parse `1,234` style counts
fn thousands(text: &str) -> Option<u32> {
    let mut groups = text.split(',');
    let first = groups.next().and_then(canonical_u32)?;
    groups.try_fold(first, |total, group| {
        if group.len() != 3 || !group.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        total.checked_mul(1000)?.checked_add(group.parse().ok()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_reads_grouped_counts_only() {
        assert_eq!(thousands("7"), Some(7));
        assert_eq!(thousands("1,234"), Some(1234));
        assert_eq!(thousands("12,345,678"), Some(12_345_678));
        assert_eq!(thousands("1,23"), None);
        assert_eq!(thousands("01"), None);
        assert_eq!(thousands("99,999,999,999"), None);
    }
}
