//! Item classes and the local stats their modifiers roll
//!
//! Weapons and flasks roll local versions of many stats. Armour rolls local
//! defences (armour, evasion, energy shield, ward, block) but global
//! offence, so `8% increased Attack Speed` on gloves is the global stat.
//! Jewellery rolls global stats. A stat that every prefix and suffix rolls
//! together with a local stat, such as the `PoE2` weapon hybrid
//! `# to all Attributes`, counts as local too.

/// How an item class treats local stats
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClassKind {
    Weapon,
    Armour,
    Flask,
    Jewellery,
    /// Jewels and anything else: no preference
    Other,
}

/// The local stats of a description, ordered by how strongly they tie it
/// to armour
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Local {
    None,
    Other,
    Defence,
}

const DEFENCES: [&str; 6] = [
    "physical_damage_reduction",
    "armour",
    "evasion",
    "energy_shield",
    "ward",
    "block",
];

impl Local {
    pub(super) fn of<'a>(stats: impl IntoIterator<Item = &'a str>) -> Self {
        stats
            .into_iter()
            .filter(|stat| stat.starts_with("local_"))
            .map(|stat| {
                if DEFENCES.iter().any(|defence| stat.contains(defence)) {
                    Self::Defence
                } else {
                    Self::Other
                }
            })
            .max()
            .unwrap_or(Self::None)
    }
}

impl ClassKind {
    /// Kind of a class as the clipboard prints it, such as `Body Armours`
    pub(super) fn of(class: &str) -> Self {
        match class {
            "Body Armours" | "Boots" | "Gloves" | "Helmets" | "Shields" | "Bucklers" | "Foci" => {
                Self::Armour
            }
            "Claws"
            | "Daggers"
            | "Rune Daggers"
            | "One Hand Axes"
            | "One Hand Maces"
            | "One Hand Swords"
            | "Thrusting One Hand Swords"
            | "Sceptres"
            | "Wands"
            | "Two Hand Axes"
            | "Two Hand Maces"
            | "Two Hand Swords"
            | "Bows"
            | "Crossbows"
            | "Staves"
            | "Warstaves"
            | "Quarterstaves"
            | "Spears"
            | "Flails"
            | "Talismans"
            | "Fishing Rods" => Self::Weapon,
            "Life Flasks"
            | "Mana Flasks"
            | "Hybrid Flasks"
            | "Utility Flasks"
            | "Critical Utility Flasks"
            | "Charms"
            | "Tinctures" => Self::Flask,
            "Amulets" | "Rings" | "Belts" | "Quivers" => Self::Jewellery,
            _ => Self::Other,
        }
    }

    /// How well a description with these local stats fits; higher is better
    pub(super) const fn rank(self, local: Local) -> u8 {
        match (self, local) {
            (Self::Weapon | Self::Flask, Local::Defence | Local::Other)
            | (Self::Armour, Local::Defence)
            | (Self::Jewellery, Local::None) => 2,
            (Self::Armour, Local::Other) => 0,
            _ => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armour_prefers_local_defences_and_global_offence() {
        let armour = ClassKind::of("Gloves");
        let defence = Local::of(["local_energy_shield"]);
        let speed = Local::of(["local_attack_speed_+%"]);
        assert_eq!(defence, Local::Defence);
        assert!(armour.rank(defence) > armour.rank(Local::None));
        assert!(armour.rank(Local::None) > armour.rank(speed));
        let weapon = ClassKind::of("Bows");
        assert!(weapon.rank(speed) > weapon.rank(Local::None));
        assert_eq!(Local::of(["base_maximum_life"]), Local::None);
    }
}
