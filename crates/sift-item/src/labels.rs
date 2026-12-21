//! Client strings the clipboard format uses, per language
//!
//! Only English exists today. Other client languages add a `Labels` table
//! here, so the parser itself stays language-neutral.

use crate::{
    Labels,
    flag::{Flag, Influence},
    item::Rarity,
    modifier::Annotation,
};

/// Client language of the copied text
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Language {
    #[default]
    English,
}

impl Language {
    pub(crate) const fn labels(self) -> &'static Labels {
        match self {
            Self::English => &ENGLISH,
        }
    }
}

const ENGLISH: Labels = Labels {
    item_class: "Item Class: ",
    rarity: "Rarity: ",
    rarities: [
        ("Normal", Rarity::Normal),
        ("Magic", Rarity::Magic),
        ("Rare", Rarity::Rare),
        ("Unique", Rarity::Unique),
        ("Gem", Rarity::Gem),
        ("Currency", Rarity::Currency),
        ("Divination Card", Rarity::DivinationCard),
        ("Quest", Rarity::Quest),
    ],
    unusable: "You cannot use this item. Its stats will be ignored",
    requirements: "Requirements:",
    requires: "Requires: ",
    sockets: "Sockets: ",
    note: "Note: ",
    flags: [
        ("Corrupted", Flag::Corrupted),
        ("Twice Corrupted", Flag::TwiceCorrupted),
        ("Mirrored", Flag::Mirrored),
        ("Split", Flag::Split),
        ("Unidentified", Flag::Unidentified),
        ("Unmodifiable", Flag::Unmodifiable),
        ("Sanctified", Flag::Sanctified),
        ("Fractured Item", Flag::Fractured),
        ("Synthesised Item", Flag::Synthesised),
        ("Foil Unique", Flag::Foil),
        ("Shaper Item", Flag::Influence(Influence::Shaper)),
        ("Elder Item", Flag::Influence(Influence::Elder)),
        ("Crusader Item", Flag::Influence(Influence::Crusader)),
        ("Redeemer Item", Flag::Influence(Influence::Redeemer)),
        ("Hunter Item", Flag::Influence(Influence::Hunter)),
        ("Warlord Item", Flag::Influence(Influence::Warlord)),
        (
            "Searing Exarch Item",
            Flag::Influence(Influence::SearingExarch),
        ),
        (
            "Eater of Worlds Item",
            Flag::Influence(Influence::EaterOfWorlds),
        ),
    ],
    unidentified_tier: ("Unidentified (Tier ", ")"),
    annotations: [
        (" (implicit)", Annotation::Implicit),
        (" (enchant)", Annotation::Enchant),
        (" (crafted)", Annotation::Crafted),
        (" (fractured)", Annotation::Fractured),
        (" (desecrated)", Annotation::Desecrated),
        (" (rune)", Annotation::Rune),
        (" (added rune)", Annotation::AddedRune),
        (" (scourge)", Annotation::Scourge),
    ],
    unscalable: " \u{2014} Unscalable Value",
    item_level: "Item Level",
    quality: "Quality",
    stack_size: "Stack Size",
    gem_level: "Level",
    map_tiers: ["Map Tier", "Waystone Tier"],
    name_tier: (" (Tier ", ")"),
    level: "Level",
    strength: ["Str", "Strength"],
    dexterity: ["Dex", "Dexterity"],
    intelligence: ["Int", "Intelligence"],
};

impl Labels {
    pub(crate) fn rarity_text<'a>(&'a self, rarity: &'a Rarity) -> &'a str {
        match rarity {
            Rarity::Other(text) => text,
            known => self
                .rarities
                .iter()
                .find_map(|(text, r)| (r == known).then_some(*text))
                .unwrap_or_default(),
        }
    }

    pub(crate) fn flag_text(&self, flag: Flag) -> Option<&'static str> {
        self.flags
            .iter()
            .find_map(|(text, f)| (*f == flag).then_some(*text))
    }

    pub(crate) fn annotation_text(&self, annotation: Annotation) -> &'static str {
        self.annotations
            .iter()
            .find_map(|(text, a)| (*a == annotation).then_some(*text))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_variant_has_text() {
        let labels = Language::English.labels();
        for (text, rarity) in &labels.rarities {
            assert_eq!(labels.rarity_text(rarity), *text);
        }
        for (text, annotation) in labels.annotations {
            assert_eq!(labels.annotation_text(annotation), text);
        }
        for (text, flag) in labels.flags {
            assert_eq!(labels.flag_text(flag), Some(text));
        }
    }
}
