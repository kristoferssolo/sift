//! The searchable modifiers of one tool, grouped the way a player reads them

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Serialize};
use sift_data::{Pool as DataPool, PoolMod, Tables};

use crate::engine::bits::Bits;

/// Stable name of an [`Entry`], from the game's own stat ids
///
/// Stat ids outlive wording and roll changes, so a stored id still finds its
/// entry after a game data update.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(String);

impl EntryId {
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Something a player can want or avoid: one modifier effect in all its tiers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Every stat id that shows this effect, sorted; the first is canonical
    ids: Vec<EntryId>,
    lines: Vec<String>,
    /// Documents that show the effect
    pub(super) documents: Bits,
}

impl Entry {
    /// Canonical id, for presets
    #[must_use]
    pub fn id(&self) -> &EntryId {
        // `Catalog` builds no entry without an id
        self.ids
            .first()
            .unwrap_or(const { &EntryId(String::new()) })
    }

    /// Whether `id` names this entry, canonical or not
    #[must_use]
    pub fn is_named(&self, id: &EntryId) -> bool {
        self.ids.binary_search(id).is_ok()
    }

    /// Lines as items show them, with `#` for every number
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

/// Modifiers that show the same lines: usually the tiers of one affix
///
/// A search cannot tell them apart, so they are searched as one. Modifiers
/// with only reward lines share a document that no entry points to, so every
/// fragment avoids them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Document {
    /// Shown lines, each with the wordings its roll picks from
    pub(super) shown: BTreeSet<BTreeSet<String>>,
    /// Reward lines, which items may or may not print
    pub(super) rewards: BTreeSet<String>,
    /// Affix names, printed in magic item names and advanced descriptions
    pub(super) names: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub(super) struct Catalog {
    pub(super) documents: Vec<Document>,
    pub(super) entries: Vec<Entry>,
    /// Names of the base items
    pub(super) bases: BTreeSet<String>,
}

impl Catalog {
    pub(super) fn new(tables: &Tables, pool: &DataPool) -> Self {
        let mut documents: BTreeMap<BTreeSet<BTreeSet<String>>, Document> = BTreeMap::new();
        let mut effects = Effects::default();
        for modifier in &pool.mods {
            let shown = shown(tables, modifier);
            effects.add(tables, modifier);
            let document = documents.entry(shown.clone()).or_default();
            document.shown = shown;
            document.rewards.extend(
                modifier
                    .lines
                    .iter()
                    .filter(|line| line.stat.is_none())
                    .flat_map(|line| &line.texts)
                    .filter_map(|text| tables.text(*text))
                    .map(str::to_owned),
            );
            document.names.extend(name(tables, modifier));
        }
        let documents: Vec<Document> = documents.into_values().collect();
        Self {
            entries: effects.entries(&documents),
            documents,
            bases: bases(tables, pool),
        }
    }
}

fn shown(tables: &Tables, modifier: &PoolMod) -> BTreeSet<BTreeSet<String>> {
    modifier
        .lines
        .iter()
        .filter(|line| line.stat.is_some())
        .map(|line| {
            line.texts
                .iter()
                .filter_map(|text| tables.text(*text))
                .map(str::to_owned)
                .collect()
        })
        .collect()
}

fn name(tables: &Tables, modifier: &PoolMod) -> Option<String> {
    let row = usize::try_from(modifier.modifier).ok()?;
    let name = tables.modifiers.get(row)?.name?;
    tables.text(name).map(str::to_owned)
}

fn bases(tables: &Tables, pool: &DataPool) -> BTreeSet<String> {
    tables
        .bases
        .iter()
        .filter(|base| pool.classes.contains(&base.class))
        .filter_map(|base| tables.text(base.name))
        .map(str::to_owned)
        .collect()
}

/// Lines and stat ids joined into effects: ids that show the same line are
/// one effect, and so are the lines of one id
#[derive(Default)]
struct Effects(Vec<(BTreeSet<EntryId>, BTreeSet<String>)>);

impl Effects {
    fn add(&mut self, tables: &Tables, modifier: &PoolMod) {
        for line in &modifier.lines {
            let Some(id) = line.stat.and_then(|stat| tables.text(stat)) else {
                continue;
            };
            let mut ids = BTreeSet::from([EntryId::new(id)]);
            let mut lines: BTreeSet<String> = line
                .texts
                .iter()
                .filter_map(|text| tables.text(*text))
                .map(str::to_owned)
                .collect();
            for (other_ids, other_lines) in self
                .0
                .extract_if(.., |(i, l)| !i.is_disjoint(&ids) || !l.is_disjoint(&lines))
                .collect::<Vec<_>>()
            {
                ids.extend(other_ids);
                lines.extend(other_lines);
            }
            self.0.push((ids, lines));
        }
    }

    /// Entries in the order of their lines
    fn entries(self, documents: &[Document]) -> Vec<Entry> {
        let mut entries: Vec<Entry> = self
            .0
            .into_iter()
            .map(|(ids, lines)| {
                let mut found = Bits::new(documents.len());
                for (at, document) in documents.iter().enumerate() {
                    if document
                        .shown
                        .iter()
                        .flatten()
                        .any(|text| lines.contains(text))
                    {
                        found.insert(at);
                    }
                }
                Entry {
                    ids: ids.into_iter().collect(),
                    lines: lines.into_iter().collect(),
                    documents: found,
                }
            })
            .collect();
        entries.sort_by(|a, b| a.lines.cmp(&b.lines));
        entries
    }
}
