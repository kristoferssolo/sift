//! The item of a fetched listing
//!
//! Only the type line is relied on. Properties, sockets and modifiers are
//! read leniently: an entry of another shape is left out and the listing
//! stays, because GGG changes item JSON between leagues.

use std::{collections::BTreeMap, mem};

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;
use sift_item::{ModSource, Rarity};

/// What a listing's item is
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemSummary {
    /// Unique or rare name; `None` for items without one
    pub name: Option<String>,
    /// Full type line, with magic affixes
    pub type_line: String,
    pub base_type: Option<String>,
    pub rarity: Option<Rarity>,
    pub item_level: Option<u32>,
    pub identified: bool,
    pub corrupted: bool,
    pub mirrored: bool,
    pub stack_size: Option<u32>,
    /// Icon URL on GGG's CDN
    pub icon: Option<String>,
    pub note: Option<String>,
    pub details: ItemDetails,
}

/// What an item's tooltip says below its name
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ItemDetails {
    /// Property lines, such as `Quality +20%`
    pub properties: Vec<String>,
    /// Requirements, such as `Level 68` or `194 Int`
    pub requirements: Vec<String>,
    pub sockets: usize,
    /// Size of the largest linked socket group; 0 without linked sockets
    pub links: usize,
    /// Modifiers in the order the game shows them
    pub mods: Vec<ListedMod>,
}

/// One modifier of a listed item
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListedMod {
    pub source: ModSource,
    /// The modifier's lines
    pub text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawItem {
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: String,
    base_type: Option<String>,
    rarity: Option<String>,
    frame_type: Option<u32>,
    ilvl: Option<u32>,
    #[serde(default)]
    identified: bool,
    #[serde(default)]
    corrupted: bool,
    #[serde(default)]
    duplicated: bool,
    stack_size: Option<u32>,
    icon: Option<String>,
    note: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    properties: Vec<RawProperty>,
    #[serde(default, deserialize_with = "lenient")]
    requirements: Vec<RawProperty>,
    #[serde(default, deserialize_with = "lenient")]
    sockets: Vec<RawSocket>,
    #[serde(default, deserialize_with = "lenient")]
    enchant_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    scourge_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    rune_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    implicit_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    fractured_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    explicit_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    crafted_mods: Vec<RawMod>,
    #[serde(default, deserialize_with = "lenient")]
    desecrated_mods: Vec<RawMod>,
}

/// A property or requirement
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProperty {
    name: String,
    /// Each value and the id of its colour
    #[serde(default)]
    values: Vec<(String, Value)>,
    #[serde(default)]
    display_mode: u8,
}

#[derive(Deserialize)]
struct RawSocket {
    /// Sockets of one group are linked, on `PoE1`
    group: u32,
    /// Rune sockets carry a type instead of a colour, on `PoE2`
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawMod {
    /// `PoE1`
    Text(String),
    /// `PoE2`
    Described { description: String },
}

/// The entries of a list that have the shape of `T`
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    let entries = match Value::deserialize(deserializer)? {
        Value::Array(entries) => entries,
        _ => Vec::new(),
    };
    Ok(entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect())
}

impl RawProperty {
    /// The property as the game writes it, without a colon
    fn text(&self) -> String {
        let name = plain(&self.name);
        let values: Vec<String> = self.values.iter().map(|(value, _)| plain(value)).collect();
        match self.display_mode {
            _ if values.is_empty() => name,
            _ if name.is_empty() => values.join(", "),
            1 => format!("{} {name}", values.join(", ")),
            3 => fill(&name, values),
            _ => format!("{name} {}", values.join(", ")),
        }
    }
}

/// `name` with its numbered placeholders, such as `{0}`, replaced
///
/// Each value is used once and never read for placeholders itself, so the
/// text cannot outgrow the reply it came from.
fn fill(name: &str, values: Vec<String>) -> String {
    let mut values: Vec<_> = values.into_iter().map(Some).collect();
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some((before, tail)) = rest.split_once('{') {
        out.push_str(before);
        let digits = tail.trim_start_matches(|c: char| c.is_ascii_digit());
        let value = digits.strip_prefix('}').and_then(|after| {
            let number = tail.strip_suffix(digits)?.parse::<usize>().ok()?;
            Some((values.get_mut(number)?.take()?, after))
        });
        if let Some((value, after)) = value {
            out.push_str(&value);
            rest = after;
        } else {
            out.push('{');
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// `text` without `PoE2`'s `[Tag]` and `[Tag|Shown]` glossary links
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, link)) = rest.split_once('[') {
        let Some((link, after)) = link.split_once(']') else {
            break;
        };
        out.push_str(before);
        out.push_str(link.rsplit_once('|').map_or(link, |(_, shown)| shown));
        rest = after;
    }
    out.push_str(rest);
    out
}

impl ItemDetails {
    fn take(raw: &mut RawItem) -> Self {
        let mods = [
            (ModSource::Enchant, mem::take(&mut raw.enchant_mods)),
            (ModSource::Scourge, mem::take(&mut raw.scourge_mods)),
            (ModSource::Rune, mem::take(&mut raw.rune_mods)),
            (ModSource::Implicit, mem::take(&mut raw.implicit_mods)),
            (ModSource::Fractured, mem::take(&mut raw.fractured_mods)),
            (ModSource::Explicit, mem::take(&mut raw.explicit_mods)),
            (ModSource::Crafted, mem::take(&mut raw.crafted_mods)),
            (ModSource::Desecrated, mem::take(&mut raw.desecrated_mods)),
        ];
        let mods = mods.into_iter().flat_map(|(source, mods)| {
            mods.into_iter().map(move |text| {
                let (RawMod::Text(text) | RawMod::Described { description: text }) = text;
                ListedMod {
                    source,
                    text: plain(&text),
                }
            })
        });
        let mut groups = BTreeMap::<u32, usize>::new();
        for socket in raw.sockets.iter().filter(|socket| socket.kind.is_none()) {
            let size = groups.entry(socket.group).or_default();
            *size = size.saturating_add(1);
        }
        Self {
            properties: raw.properties.iter().map(RawProperty::text).collect(),
            requirements: raw.requirements.iter().map(RawProperty::text).collect(),
            sockets: raw.sockets.len(),
            links: groups.into_values().max().filter(|n| *n > 1).unwrap_or(0),
            mods: mods.collect(),
        }
    }
}

impl From<RawItem> for ItemSummary {
    fn from(mut raw: RawItem) -> Self {
        let details = ItemDetails::take(&mut raw);
        let rarity = match (raw.rarity, raw.frame_type) {
            (Some(rarity), _) => Some(named_rarity(rarity)),
            (None, Some(frame)) => frame_rarity(frame),
            (None, None) => None,
        };
        Self {
            name: Some(raw.name).filter(|name| !name.is_empty()),
            type_line: raw.type_line,
            base_type: raw.base_type,
            rarity,
            item_level: raw.ilvl,
            identified: raw.identified,
            corrupted: raw.corrupted,
            mirrored: raw.duplicated,
            stack_size: raw.stack_size,
            icon: raw.icon,
            note: raw.note,
            details,
        }
    }
}

/// `PoE2` items name their rarity
fn named_rarity(rarity: String) -> Rarity {
    match rarity.as_str() {
        "Normal" => Rarity::Normal,
        "Magic" => Rarity::Magic,
        "Rare" => Rarity::Rare,
        "Unique" => Rarity::Unique,
        _ => Rarity::Other(rarity),
    }
}

/// `PoE1` items give a frame type only
const fn frame_rarity(frame: u32) -> Option<Rarity> {
    Some(match frame {
        0 => Rarity::Normal,
        1 | 12 => Rarity::Magic,
        2 | 13 => Rarity::Rare,
        3 | 9 | 14 => Rarity::Unique,
        4 => Rarity::Gem,
        5 => Rarity::Currency,
        6 => Rarity::DivinationCard,
        7 => Rarity::Quest,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(value: Value) -> ItemSummary {
        serde_json::from_value::<RawItem>(value).unwrap().into()
    }

    fn texts(item: &ItemSummary) -> Vec<(ModSource, &str)> {
        let mods = item.details.mods.iter();
        mods.map(|line| (line.source, line.text.as_str())).collect()
    }

    #[test]
    fn a_poe1_item_shows_its_whole_tooltip() {
        let item = item(json!({
            "name": "Dusk Ward", "typeLine": "Vaal Regalia", "frameType": 2, "ilvl": 84,
            "identified": true, "duplicated": true,
            "sockets": [
                {"group": 0, "attr": "I", "sColour": "B"},
                {"group": 0, "attr": "I", "sColour": "B"},
                {"group": 1, "attr": "S", "sColour": "R"}
            ],
            "properties": [
                {"name": "Quality", "values": [["+18%", 1]], "displayMode": 0, "type": 6},
                {"name": "Energy Shield", "values": [["453", 1]], "displayMode": 0},
                {"name": "Currently has {0} of {1} Charges",
                 "values": [["30", 0], ["60", 0]], "displayMode": 3},
                {"name": "Relic", "values": [], "displayMode": 0}
            ],
            "requirements": [
                {"name": "Level", "values": [["68", 0]], "displayMode": 0},
                {"name": "Int", "values": [["194", 0]], "displayMode": 1}
            ],
            "implicitMods": ["+1 to Level of all Skill Gems"],
            "explicitMods": ["39% increased Energy Shield"],
            "craftedMods": ["+16 to Intelligence"]
        }));
        let details = &item.details;
        assert_eq!(
            details.properties,
            [
                "Quality +18%",
                "Energy Shield 453",
                "Currently has 30 of 60 Charges",
                "Relic"
            ]
        );
        assert_eq!(details.requirements, ["Level 68", "194 Int"]);
        assert_eq!((details.sockets, details.links), (3, 2));
        assert!(item.mirrored);
        assert_eq!(
            texts(&item),
            [
                (ModSource::Implicit, "+1 to Level of all Skill Gems"),
                (ModSource::Explicit, "39% increased Energy Shield"),
                (ModSource::Crafted, "+16 to Intelligence"),
            ]
        );
    }

    #[test]
    fn a_poe2_item_reads_without_its_glossary_links() {
        let item = item(json!({
            "typeLine": "Rider Bow", "rarity": "Rare", "identified": true,
            "sockets": [{"group": 0, "type": "rune"}, {"group": 0, "type": "rune"}],
            "properties": [
                {"name": "[Quality]", "values": [["+20%", 1]], "displayMode": 0},
                {"name": "[Critical|Critical Hit] Chance", "values": [["5%", 0]], "displayMode": 0}
            ],
            "explicitMods": [
                {"description": "Adds 5 to 82 [Lightning|Lightning] Damage", "hash": "x"}
            ]
        }));
        assert_eq!(
            item.details.properties,
            ["Quality +20%", "Critical Hit Chance 5%"]
        );
        assert_eq!((item.details.sockets, item.details.links), (2, 0));
        assert_eq!(
            texts(&item),
            [(ModSource::Explicit, "Adds 5 to 82 Lightning Damage")]
        );
        assert_eq!(plain("an [open link"), "an [open link");
    }

    #[test]
    fn placeholders_are_filled_once_and_only_in_the_name() {
        let fill = |name, values: &[&str]| {
            super::fill(name, values.iter().map(ToString::to_string).collect())
        };
        assert_eq!(fill("{1} of {0}", &["{1}{1}", "{0}"]), "{0} of {1}{1}");
        assert_eq!(fill("{0} {0} {7} {x} {", &["a"]), "a {0} {7} {x} {");
    }

    #[test]
    fn a_huge_socket_list_is_counted_in_one_pass() {
        let sockets: Vec<Value> = (0..100_000).map(|n| json!({"group": n % 2})).collect();
        let item = item(json!({"typeLine": "Ring", "sockets": sockets}));
        assert_eq!(
            (item.details.sockets, item.details.links),
            (100_000, 50_000)
        );
    }

    #[test]
    fn details_of_another_shape_are_left_out() {
        let item = item(json!({
            "typeLine": "Ring", "sockets": "none", "requirements": null,
            "properties": [{"label": "?"}, {"name": "Quality", "values": [["+5%", 1]]}],
            "explicitMods": [7, "+5 to Strength"]
        }));
        assert_eq!(item.details.properties, ["Quality +5%"]);
        assert_eq!(texts(&item), [(ModSource::Explicit, "+5 to Strength")]);
    }
}
