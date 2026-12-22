//! What a listing shows: its row, its full item and whether its seller can
//! be asked

use sift_item::{ModSource, Rarity};
use sift_theme::ModKind;
use sift_trade::{ItemSummary, Listing, Presence, Whisper};
use sift_widgets::theme::TextClass;

use crate::tabs::price::text;

/// The message a click on the listing's button sends, if there is one
///
/// The trade API words a whisper for listings sold in person. Instant
/// buyouts need a trade login (B4) and offline sellers cannot answer.
pub(super) fn whisper(listing: &Listing) -> Option<&Whisper> {
    listing
        .whisper
        .as_ref()
        .filter(|_| listing.seller.presence != Presence::Offline)
}

/// A listed item's full text
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Details<'a> {
    pub(super) name: &'a str,
    pub(super) rarity: TextClass,
    /// Base type, item level, properties and requirements, a line each
    pub(super) facts: Vec<String>,
    /// Mods and states such as corruption, in the game's order
    pub(super) mods: Vec<(&'a str, TextClass)>,
}

impl<'a> Details<'a> {
    pub(super) fn new(item: &'a ItemSummary) -> Self {
        let details = &item.details;
        let base = item
            .name
            .is_some()
            .then(|| item.base_type.as_ref().unwrap_or(&item.type_line).clone());
        let level = item.item_level.map(|level| format!("Item level {level}"));
        let sockets = match (details.links, details.sockets) {
            (_, 0) => None,
            (0, 1) => Some("1 socket".to_owned()),
            (0, sockets) => Some(format!("{sockets} sockets")),
            (links, _) => Some(format!("{links} links")),
        };
        let properties = details.properties.iter().cloned().chain(sockets);
        let requirements = match details.requirements.as_slice() {
            [] => String::new(),
            requirements => format!("Requires {}", requirements.join(", ")),
        };
        let facts = [
            join(base.into_iter().chain(level)),
            join(properties),
            requirements,
        ];
        let states = [
            (!item.identified, "Unidentified"),
            (item.corrupted, "Corrupted"),
            (item.mirrored, "Mirrored"),
        ];
        let mods = details
            .mods
            .iter()
            .map(|line| (line.text.as_str(), mod_class(line.source)));
        let states = states
            .into_iter()
            .filter(|(holds, _)| *holds)
            .map(|(_, state)| (state, TextClass::Mod(ModKind::Corrupted)));
        Self {
            name: item.name.as_ref().unwrap_or(&item.type_line),
            rarity: text::rarity_class(item.rarity.as_ref().or(Some(&Rarity::Normal))),
            facts: facts.into_iter().filter(|line| !line.is_empty()).collect(),
            mods: mods.chain(states).collect(),
        }
    }
}

fn join(parts: impl Iterator<Item = String>) -> String {
    parts.collect::<Vec<_>>().join(" · ")
}

const fn mod_class(source: ModSource) -> TextClass {
    TextClass::Mod(match source {
        ModSource::Implicit => ModKind::Implicit,
        ModSource::Enchant | ModSource::Rune => ModKind::Enchant,
        ModSource::Crafted => ModKind::Crafted,
        ModSource::Fractured => ModKind::Fractured,
        _ => ModKind::Explicit,
    })
}
