//! Semantic keys that select rarity and mod colours
use crate::{
    Color,
    schema::{ModTokens, RarityTokens},
};

/// Item rarity, as far as it picks a colour
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Gem,
    Currency,
}

impl Rarity {
    pub const ALL: [Self; 6] = [
        Self::Normal,
        Self::Magic,
        Self::Rare,
        Self::Unique,
        Self::Gem,
        Self::Currency,
    ];
}

/// The kind of a mod line, as far as it picks a colour
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModKind {
    Explicit,
    Implicit,
    Augmented,
    Crafted,
    Fractured,
    Enchant,
    Corrupted,
}

impl ModKind {
    pub const ALL: [Self; 7] = [
        Self::Explicit,
        Self::Implicit,
        Self::Augmented,
        Self::Crafted,
        Self::Fractured,
        Self::Enchant,
        Self::Corrupted,
    ];
}

impl RarityTokens {
    #[must_use]
    pub const fn get(&self, rarity: Rarity) -> Color {
        match rarity {
            Rarity::Normal => self.normal,
            Rarity::Magic => self.magic,
            Rarity::Rare => self.rare,
            Rarity::Unique => self.unique,
            Rarity::Gem => self.gem,
            Rarity::Currency => self.currency,
        }
    }
}

impl ModTokens {
    #[must_use]
    pub const fn get(&self, kind: ModKind) -> Color {
        match kind {
            ModKind::Explicit => self.explicit,
            ModKind::Implicit => self.implicit,
            ModKind::Augmented => self.augmented,
            ModKind::Crafted => self.crafted,
            ModKind::Fractured => self.fractured,
            ModKind::Enchant => self.enchant,
            ModKind::Corrupted => self.corrupted,
        }
    }
}
