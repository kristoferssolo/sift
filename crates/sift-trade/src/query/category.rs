//! Trade category ids of English item classes
//!
//! The `PoE2` ids come from the trade site's `data/filters` list (R7
//! snapshot, 2026-12-21); the `PoE1` ids are the ones Awakened `PoE` Trade
//! searches with. Classes not listed here search without a category.

use sift_game::Game;

const POE1: &[(&str, &str)] = &[
    ("Amulets", "accessory.amulet"),
    ("Rings", "accessory.ring"),
    ("Belts", "accessory.belt"),
    ("Trinkets", "accessory.trinket"),
    ("Body Armours", "armour.chest"),
    ("Boots", "armour.boots"),
    ("Gloves", "armour.gloves"),
    ("Helmets", "armour.helmet"),
    ("Shields", "armour.shield"),
    ("Quivers", "armour.quiver"),
    ("Bows", "weapon.bow"),
    ("Claws", "weapon.claw"),
    ("Daggers", "weapon.dagger"),
    ("Rune Daggers", "weapon.runedagger"),
    ("One Hand Axes", "weapon.oneaxe"),
    ("One Hand Maces", "weapon.onemace"),
    ("One Hand Swords", "weapon.onesword"),
    ("Thrusting One Hand Swords", "weapon.onesword"),
    ("Sceptres", "weapon.sceptre"),
    ("Staves", "weapon.staff"),
    ("Warstaves", "weapon.warstaff"),
    ("Two Hand Axes", "weapon.twoaxe"),
    ("Two Hand Maces", "weapon.twomace"),
    ("Two Hand Swords", "weapon.twosword"),
    ("Wands", "weapon.wand"),
    ("Fishing Rods", "weapon.rod"),
    ("Jewels", "jewel"),
    ("Abyss Jewels", "jewel.abyss"),
    ("Life Flasks", "flask"),
    ("Mana Flasks", "flask"),
    ("Hybrid Flasks", "flask"),
    ("Utility Flasks", "flask"),
    ("Tinctures", "tincture"),
];

const POE2: &[(&str, &str)] = &[
    ("Amulets", "accessory.amulet"),
    ("Rings", "accessory.ring"),
    ("Belts", "accessory.belt"),
    ("Body Armours", "armour.chest"),
    ("Boots", "armour.boots"),
    ("Gloves", "armour.gloves"),
    ("Helmets", "armour.helmet"),
    ("Shields", "armour.shield"),
    ("Bucklers", "armour.buckler"),
    ("Targes", "armour.targe"),
    ("Foci", "armour.focus"),
    ("Quivers", "armour.quiver"),
    ("Bows", "weapon.bow"),
    ("Crossbows", "weapon.crossbow"),
    ("Claws", "weapon.claw"),
    ("Daggers", "weapon.dagger"),
    ("Spears", "weapon.spear"),
    ("Flails", "weapon.flail"),
    ("One Hand Axes", "weapon.oneaxe"),
    ("One Hand Maces", "weapon.onemace"),
    ("One Hand Swords", "weapon.onesword"),
    ("Two Hand Axes", "weapon.twoaxe"),
    ("Two Hand Maces", "weapon.twomace"),
    ("Two Hand Swords", "weapon.twosword"),
    ("Quarterstaves", "weapon.warstaff"),
    ("Talismans", "weapon.talisman"),
    ("Wands", "weapon.wand"),
    ("Sceptres", "weapon.sceptre"),
    ("Staves", "weapon.staff"),
    ("Jewels", "jewel"),
    ("Life Flasks", "flask.life"),
    ("Mana Flasks", "flask.mana"),
    ("Charms", "flask.charm"),
    ("Relics", "sanctum.relic"),
];

/// Trade category id of an item class as the clipboard prints it
pub(super) fn of(game: Game, class: &str) -> Option<&'static str> {
    let table = match game {
        Game::Poe1 => POE1,
        Game::Poe2 => POE2,
    };
    table
        .iter()
        .find_map(|(name, id)| (*name == class).then_some(*id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_map_per_game() {
        assert_eq!(of(Game::Poe1, "Body Armours"), Some("armour.chest"));
        assert_eq!(of(Game::Poe2, "Quarterstaves"), Some("weapon.warstaff"));
        assert_eq!(of(Game::Poe1, "Crossbows"), None);
        assert_eq!(of(Game::Poe2, "Life Flasks"), Some("flask.life"));
        assert_eq!(of(Game::Poe2, "Stackable Currency"), None);
    }
}
