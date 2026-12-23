//! What a clipboard item tells the matcher

use std::{collections::HashMap, sync::Arc};

use sift_data::Tables;
use sift_game::Game;
use sift_item::{CopyMode, Flag, Influence, Item, ModHeader, ModSource, Rarity};

use crate::{FilterRarity, matcher::Context};

/// Base type names from game data, to find the base inside a magic item name
///
/// Without it the matcher reads a base type only from the name plate of
/// identified rare and unique items, and from names that carry no affixes.
#[derive(Clone, Debug, Default)]
pub struct BaseTypes {
    /// Item class by base name, `None` for a name several classes share
    names: HashMap<String, Option<Arc<str>>>,
    /// Most words in one base name
    max_words: usize,
}

impl BaseTypes {
    #[must_use]
    pub fn new(tables: &Tables) -> Self {
        let classes: Vec<Option<Arc<str>>> = tables
            .classes
            .iter()
            .map(|class| tables.text(*class).map(Arc::from))
            .collect();
        let mut names: HashMap<String, Option<Arc<str>>> = HashMap::new();
        for base in &tables.bases {
            let Some(name) = tables.text(base.name) else {
                continue;
            };
            let row = usize::try_from(base.class).ok();
            let class = row.and_then(|row| classes.get(row)).cloned().flatten();
            names
                .entry(name.to_owned())
                .and_modify(|known| {
                    if *known != class {
                        *known = None;
                    }
                })
                .or_insert(class);
        }
        let max_words = names
            .keys()
            .map(|name| name.split(' ').count())
            .max()
            .unwrap_or_default();
        Self { names, max_words }
    }

    /// Base types of the embedded English data for one game
    ///
    /// # Errors
    /// Returns the `sift-data` error when the embedded bundle does not load.
    pub fn baseline(game: Game) -> Result<Self, sift_data::Error> {
        sift_data::baseline(game).map(|tables| Self::new(&tables))
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    /// Item class of a base type as the game data writes it; `None` for an
    /// unknown name and for one that several classes share
    #[must_use]
    pub fn class(&self, name: &str) -> Option<&str> {
        self.names.get(name)?.as_deref()
    }

    /// Longest base name made of whole words of `name`; `None` when two
    /// different bases of that length fit
    fn find_in<'n>(&self, name: &'n str) -> Option<&'n str> {
        let bounds: Vec<(usize, usize)> = name
            .split(' ')
            .scan(0_usize, |start, word| {
                let begin = *start;
                let end = begin.saturating_add(word.len());
                *start = end.saturating_add(1);
                Some((begin, end))
            })
            .collect();
        let longest = self.max_words.min(bounds.len());
        for words in (1..=longest).rev() {
            let mut found = bounds.windows(words).filter_map(|window| {
                let (first, last) = (window.first()?, window.last()?);
                name.get(first.0..last.1).filter(|text| self.contains(text))
            });
            if let Some(first) = found.next() {
                // Candidates of this length settle it; never fall back to a
                // shorter base
                return found.all(|other| other == first).then_some(first);
            }
        }
        None
    }
}

/// Item values the conditions read, resolved once per verdict
pub(super) struct Facts<'i> {
    pub(super) item: &'i Item,
    pub(super) area_level: Option<u32>,
    pub(super) base_type: Option<&'i str>,
    /// `None` when the question is about every stack size
    pub(super) stack_size: Option<u32>,
    /// Whether the item can have none of the properties of gear, gems and
    /// maps
    pub(super) plain: bool,
}

/// Name prefixes the client adds to a base name on normal items
const NAME_PREFIXES: [&str; 2] = ["Superior ", "Synthesised "];

impl<'i> Facts<'i> {
    pub(super) fn new(item: &'i Item, context: &Context<'_>) -> Self {
        Self {
            item,
            area_level: context.area_level,
            base_type: base_type(item, context.bases),
            plain: context.plain_item,
            // The client prints the stack size only when it matters
            stack_size: context
                .stack_size
                .or_else(|| Some(item.stack_size().map_or(1, |stack| stack.current))),
        }
    }

    /// Currency, gems and cards count as normal items
    pub(super) fn rarity(&self) -> Option<FilterRarity> {
        match self.item.rarity()? {
            Rarity::Normal | Rarity::Gem | Rarity::Currency | Rarity::DivinationCard => {
                Some(FilterRarity::Normal)
            }
            Rarity::Magic => Some(FilterRarity::Magic),
            Rarity::Rare => Some(FilterRarity::Rare),
            Rarity::Unique => Some(FilterRarity::Unique),
            Rarity::Quest | Rarity::Other(_) => None,
        }
    }

    pub(super) fn has_flag(&self, flag: Flag) -> bool {
        self.item.flags().any(|f| f == flag)
    }

    /// Conqueror, Shaper and Elder influences; eldritch implicits have their
    /// own conditions
    pub(super) fn influences(&self) -> Vec<Influence> {
        self.item
            .influences()
            .filter(|i| !matches!(i, Influence::SearingExarch | Influence::EaterOfWorlds))
            .collect()
    }

    pub(super) fn unidentified_tier(&self) -> Option<u32> {
        self.item.flags().find_map(|flag| match flag {
            Flag::UnidentifiedTier(tier) => Some(tier),
            _ => None,
        })
    }

    /// Names of explicit modifiers; known only from an advanced copy of an
    /// identified item whose explicit headers all carry names, or from an
    /// item without modifier lines
    pub(super) fn explicit_mod_names(&self) -> Option<Vec<&'i str>> {
        if self.item.is_unidentified() {
            return None;
        }
        match self.item.copy_mode() {
            CopyMode::Indistinguishable => Some(Vec::new()),
            CopyMode::Basic => None,
            CopyMode::Advanced => self
                .item
                .modifiers()
                .filter(|m| {
                    matches!(
                        m.source(),
                        ModSource::Explicit
                            | ModSource::Crafted
                            | ModSource::Fractured
                            | ModSource::Desecrated
                            | ModSource::Unknown
                    )
                })
                .map(|m| m.header().and_then(ModHeader::name))
                .collect(),
        }
    }

    pub(super) fn has_implicit(&self) -> bool {
        self.item
            .modifiers()
            .any(|m| m.source() == ModSource::Implicit)
    }
}

/// The base type a filter sees, when the clipboard text settles it
fn base_type<'i>(item: &'i Item, bases: Option<&BaseTypes>) -> Option<&'i str> {
    let name = item.base().unwrap_or_else(|| item.name());
    let plain = undecorated(name);
    if let Some(bases) = bases {
        return [name, plain]
            .into_iter()
            .find(|candidate| bases.contains(candidate))
            .or_else(|| {
                let magic = item.base().is_none() && item.rarity() == Some(&Rarity::Magic);
                magic.then(|| bases.find_in(name)).flatten()
            });
    }
    // Without game data, trust only names the client prints undecorated
    let trusted = item.base().is_some()
        || match item.rarity()? {
            Rarity::Currency | Rarity::DivinationCard | Rarity::Gem => true,
            Rarity::Normal => item.quality().is_none(),
            Rarity::Magic | Rarity::Rare | Rarity::Unique => item.is_unidentified(),
            Rarity::Quest | Rarity::Other(_) => false,
        };
    (trusted && plain == name).then_some(name)
}

/// Strip `Superior ` style prefixes and a trailing `(Tier 16)` style note
fn undecorated(name: &str) -> &str {
    let name = NAME_PREFIXES
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    name.strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .map_or(name, |(base, _)| base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bases(names: &[&str]) -> BaseTypes {
        BaseTypes {
            names: names.iter().map(|n| ((*n).to_owned(), None)).collect(),
            max_words: names
                .iter()
                .map(|n| n.split(' ').count())
                .max()
                .unwrap_or(0),
        }
    }

    #[test]
    fn magic_names_resolve_to_the_longest_base() {
        let bases = bases(&["Ring", "Gold Ring", "Leather Belt"]);
        assert_eq!(
            bases.find_in("Sapphire Gold Ring of the Lynx"),
            Some("Gold Ring")
        );
        assert_eq!(bases.find_in("Heavy Leather Belt"), Some("Leather Belt"));
        assert_eq!(bases.find_in("Mysterious Thing"), None);
    }

    #[test]
    fn decorations_are_stripped() {
        assert_eq!(
            undecorated("Superior Titanium Spirit Shield"),
            "Titanium Spirit Shield"
        );
        assert_eq!(undecorated("Uncut Skill Gem (Level 19)"), "Uncut Skill Gem");
        assert_eq!(undecorated("Gold Ring"), "Gold Ring");
    }

    #[test]
    fn ambiguous_magic_names_stay_unknown() {
        let bases = bases(&["Amber Amulet", "Gold Amulet", "Amulet"]);
        assert_eq!(bases.find_in("Amber Amulet Gold Amulet"), None);
    }
}
