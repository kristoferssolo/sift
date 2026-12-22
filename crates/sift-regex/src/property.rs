use serde::{Deserialize, Serialize};
use sift_game::Game;

use crate::tool::Tool;

/// Number the game prints on an item outside its modifiers
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Property {
    /// `PoE1` since 3.30, where it replaced the item quantity of maps
    AtlasDrops,
    /// `PoE1` maps copied before 3.30
    ItemQuantity,
    ItemRarity,
    PackSize,
    MoreMaps,
    MoreThreads,
    MoreCurrency,
    MoreDivinationCards,
    /// Tier of a map or waystone
    Tier,
    MonsterRarity,
    MonsterEffectiveness,
    MagicMonsters,
    RareMonsters,
    WaystoneDropChance,
    RevivesAvailable,
    Quality,
    ItemLevel,
}

/// A property and the text in front of its number
type Label = (Property, &'static str);

const POE1_MAPS: &[Label] = &[
    (Property::AtlasDrops, "Atlas Drops: +"),
    (Property::ItemQuantity, "Item Quantity: +"),
    (Property::ItemRarity, "Item Rarity: +"),
    (Property::PackSize, "Monster Pack Size: +"),
    (Property::MoreMaps, "More Maps: +"),
    (Property::MoreThreads, "More Threads: +"),
    (Property::MoreCurrency, "More Currency: +"),
    (Property::MoreDivinationCards, "More Divination Cards: +"),
    (Property::Tier, "(Tier "),
    (Property::Quality, "Quality: +"),
    (Property::ItemLevel, "Item Level: "),
];

const POE2_WAYSTONES: &[Label] = &[
    (Property::ItemRarity, "Item Rarity: +"),
    (Property::PackSize, "Pack Size: +"),
    (Property::MonsterRarity, "Monster Rarity: +"),
    (Property::MonsterEffectiveness, "Monster Effectiveness: +"),
    (Property::MagicMonsters, "Magic Monsters: +"),
    (Property::RareMonsters, "Rare Monsters: +"),
    (Property::WaystoneDropChance, "Waystone Drop Chance: +"),
    (Property::RevivesAvailable, "Revives Available: "),
    (Property::Tier, "(Tier "),
    (Property::ItemLevel, "Item Level: "),
];

const COMMON: &[Label] = &[
    (Property::Quality, "Quality: +"),
    (Property::ItemLevel, "Item Level: "),
];

impl Property {
    /// Properties thresholds can use, in display order
    pub(crate) const fn labels(game: Game, tool: Tool) -> &'static [(Self, &'static str)] {
        match (tool, game) {
            (Tool::Maps, Game::Poe1) => POE1_MAPS,
            (Tool::Waystones, Game::Poe2) => POE2_WAYSTONES,
            (Tool::Flasks | Tool::Custom, _) => COMMON,
            (Tool::Maps, Game::Poe2) | (Tool::Waystones, Game::Poe1) => &[],
        }
    }
}
