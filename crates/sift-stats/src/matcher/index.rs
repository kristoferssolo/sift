//! Lookup tables built once from a game data bundle

use std::collections::HashMap;

use sift_data::{Condition, Tables, Text};
use sift_game::Game;

use crate::{
    group::Group,
    matcher::{
        class::Local,
        key::{self, Slot},
        trade_ids,
    },
};

/// Stat lookup tables for one game, built once from a data bundle
///
/// Building takes tens of milliseconds; keep one index per game and share it.
#[derive(Debug)]
pub struct StatIndex {
    game: Game,
    strings: Vec<String>,
    /// Key to rows of `variants`
    keys: HashMap<Box<str>, Box<[u32]>>,
    variants: Vec<Variant>,
    descriptions: Vec<Description>,
    /// First line key of a multi-line template to its largest line count
    continuations: HashMap<Box<str>, usize>,
    /// Affix name to the sorted stat ids of every modifier with that name
    names: HashMap<Box<str>, Box<[u32]>>,
}

/// One rendering of a description: its key slots and value rules
#[derive(Debug)]
pub(super) struct Variant {
    pub description: u32,
    pub slots: Box<[Slot]>,
    pub rules: Box<[Rule]>,
}

/// Trade stat of a description in one group
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Trade {
    pub group: Group,
    pub id: Text,
    pub text: Text,
    /// Variant of the description that renders the trade text, which fixes
    /// the sign the trade site expects
    pub variant: Option<u32>,
}

/// Value rule of one stat in a variant
#[derive(Clone, Copy, Debug)]
pub(super) struct Rule {
    pub min: Option<i64>,
    pub max: Option<i64>,
    /// The condition holds outside `min..=max`
    pub outside: bool,
    /// The client shows the negated value, as `reduced` variants do
    pub negate: bool,
    /// Another handler rescales the shown value, so conditions are unknown
    pub rescaled: bool,
}

/// Trade ids and stat ids shared by every variant of a description
#[derive(Debug)]
pub(super) struct Description {
    pub trades: Box<[Trade]>,
    /// Sorted dense stat ids
    pub stats: Box<[u32]>,
    pub local: Local,
    pub rolled: Rolled,
}

/// Kinds of modifiers that roll any stat of a description
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rolled {
    /// Prefix or suffix
    pub affix: bool,
    pub unique: bool,
    /// Implicit, enchantment, corruption and league kinds
    pub other: bool,
}

impl Rolled {
    pub(super) const fn any(self) -> bool {
        self.affix || self.unique || self.other
    }

    const fn union(self, other: Self) -> Self {
        Self {
            affix: self.affix || other.affix,
            unique: self.unique || other.unique,
            other: self.other || other.other,
        }
    }

    fn of(generation_type: &str) -> Self {
        match generation_type {
            "prefix" | "suffix" => Self {
                affix: true,
                ..Self::default()
            },
            "unique" => Self {
                unique: true,
                ..Self::default()
            },
            _ => Self {
                other: true,
                ..Self::default()
            },
        }
    }
}

impl StatIndex {
    /// Build the index from decoded tables
    #[must_use]
    pub fn new(game: Game, tables: Tables) -> Self {
        let mut builder = Builder {
            trade_ids: trade_ids::table(game),
            ..Builder::default()
        };
        builder.add_modifiers(&tables);
        for description in &tables.descriptions {
            builder.add(&tables, description);
        }
        builder.link_trades(&tables);
        let Builder {
            keys,
            variants,
            descriptions,
            continuations,
            names,
            ..
        } = builder;
        Self {
            game,
            strings: tables.strings,
            keys: keys.into_iter().map(|(k, v)| (k, v.into())).collect(),
            variants,
            descriptions,
            continuations,
            names: names.into_iter().map(|(k, v)| (k, v.into())).collect(),
        }
    }

    /// Build the index from the embedded English baseline
    ///
    /// # Errors
    /// Returns the bundle error if the embedded data fails validation.
    pub fn baseline(game: Game) -> Result<Self, sift_data::Error> {
        sift_data::baseline(game).map(|tables| Self::new(game, tables))
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    pub(super) fn text(&self, id: Text) -> &str {
        usize::try_from(id.0)
            .ok()
            .and_then(|i| self.strings.get(i))
            .map_or("", String::as_str)
    }

    pub(super) fn variants(&self, key: &str) -> &[u32] {
        self.keys.get(key).map_or(&[], |rows| rows)
    }

    pub(super) fn variant(&self, row: u32) -> Option<&Variant> {
        self.variants.get(usize::try_from(row).ok()?)
    }

    pub(super) fn description(&self, row: u32) -> Option<&Description> {
        self.descriptions.get(usize::try_from(row).ok()?)
    }

    /// Largest line count of a multi-line template whose first line has
    /// this key
    pub(super) fn continuation(&self, first_line: &str) -> Option<usize> {
        self.continuations.get(first_line).copied()
    }

    pub(super) fn name_stats(&self, name: &str) -> Option<&[u32]> {
        self.names.get(name).map(|stats| &**stats)
    }
}

#[derive(Default)]
struct Builder {
    keys: HashMap<Box<str>, Vec<u32>>,
    variants: Vec<Variant>,
    descriptions: Vec<Description>,
    continuations: HashMap<Box<str>, usize>,
    names: HashMap<Box<str>, Vec<u32>>,
    /// Stat id text to dense id
    stat_ids: HashMap<String, u32>,
    trade_ids: HashMap<&'static str, Vec<&'static str>>,
    /// Dense stat id to the kinds of modifiers that roll it
    rolled: HashMap<u32, Rolled>,
    /// Dense stat id to the weakest local stat any prefix or suffix rolls
    /// with it; [`Local::None`] once one rolls it without a local stat
    co_local: HashMap<u32, Local>,
}

impl Builder {
    fn stat_id(&mut self, name: &str) -> u32 {
        let next = u32::try_from(self.stat_ids.len()).unwrap_or(u32::MAX);
        *self.stat_ids.entry(name.to_owned()).or_insert(next)
    }

    fn add(&mut self, tables: &Tables, description: &sift_data::Description) {
        let Some((key, slots)) = tables.text(description.template).and_then(key::template) else {
            return;
        };
        let in_range = slots.iter().all(|slot| match slot {
            Slot::Literal(_) => true,
            Slot::Stat { index, .. } => *index < description.stats.len(),
        });
        if !in_range {
            return;
        }
        let (Some(row), Ok(variant)) = (
            self.description_row(tables, description),
            u32::try_from(self.variants.len()),
        ) else {
            return;
        };
        let rules = description
            .stats
            .iter()
            .map(|roll| rule(&roll.condition, &roll.handlers, tables))
            .collect();
        self.variants.push(Variant {
            description: row,
            slots: slots.into(),
            rules,
        });
        let mut lines = key.split('\n');
        let count = lines.clone().count();
        if count > 1
            && let Some(first) = lines.next()
        {
            let longest = self.continuations.entry(first.into()).or_default();
            *longest = (*longest).max(count);
        }
        self.keys.entry(key.into()).or_default().push(variant);
    }

    /// Row of the description's shared data; consecutive variants of one
    /// description usually repeat the same stats and trades
    fn description_row(
        &mut self,
        tables: &Tables,
        description: &sift_data::Description,
    ) -> Option<u32> {
        let names: Vec<&str> = description
            .stats
            .iter()
            .filter_map(|roll| tables.text(roll.id))
            .collect();
        let mut stats: Vec<u32> = names.iter().map(|name| self.stat_id(name)).collect();
        stats.sort_unstable();
        let mut trades: Vec<Trade> = description
            .trades
            .iter()
            .filter(|trade| tables.text(trade.id).is_some_and(|id| !id.contains('|')))
            .map(|trade| Trade {
                group: Group::of(tables.text(trade.id).unwrap_or_default()),
                id: trade.id,
                text: trade.text,
                variant: None,
            })
            .collect();
        trade_ids::prune(&mut trades, |trade| {
            let number = tables.text(trade.id).and_then(trade_ids::number);
            names.iter().any(|name| {
                self.trade_ids
                    .get(name)
                    .zip(number)
                    .is_some_and(|(owned, number)| owned.contains(&number))
            })
        });
        let trades: Box<[Trade]> = trades.into();
        if let Some(last) = self.descriptions.last()
            && *last.stats == *stats
            && last.trades == trades
        {
            return u32::try_from(self.descriptions.len().checked_sub(1)?).ok();
        }
        let row = u32::try_from(self.descriptions.len()).ok()?;
        let local = stats
            .iter()
            .filter_map(|stat| self.co_local.get(stat).copied())
            .fold(Local::of(names.iter().copied()), Local::max);
        let rolled = stats
            .iter()
            .filter_map(|stat| self.rolled.get(stat))
            .fold(Rolled::default(), |all, kind| all.union(*kind));
        self.descriptions.push(Description {
            trades,
            stats: stats.into(),
            local,
            rolled,
        });
        Some(row)
    }

    /// Point each trade at the variant of its own description whose key
    /// equals the trade text with `#` read as a number
    fn link_trades(&mut self, tables: &Tables) {
        let (mut key, mut numbers) = (String::new(), Vec::new());
        for (row, description) in self.descriptions.iter_mut().enumerate() {
            let row = u32::try_from(row).ok();
            for trade in &mut description.trades {
                let Some(text) = tables.text(trade.text) else {
                    continue;
                };
                let text = text.strip_suffix(" (Local)").unwrap_or(text);
                key::line(&text.replace('#', "1"), &mut key, &mut numbers);
                trade.variant = self.keys.get(key.as_str()).and_then(|rows| {
                    rows.iter().copied().find(|variant| {
                        usize::try_from(*variant)
                            .ok()
                            .and_then(|i| self.variants.get(i))
                            .is_some_and(|v| Some(v.description) == row)
                    })
                });
            }
        }
    }

    /// Record affix names and the kinds of modifiers that roll each stat
    fn add_modifiers(&mut self, tables: &Tables) {
        for modifier in &tables.modifiers {
            let kind = Rolled::of(tables.text(modifier.generation_type).unwrap_or_default());
            let names: Vec<&str> = modifier
                .stats
                .iter()
                .filter_map(|stat| tables.text(*stat))
                .collect();
            let local = Local::of(names.iter().copied());
            let stats: Vec<u32> = names.iter().map(|name| self.stat_id(name)).collect();
            for (stat, name) in stats.iter().zip(&names) {
                let rolled = self.rolled.entry(*stat).or_default();
                *rolled = rolled.union(kind);
                if kind.affix && !name.starts_with("local_") {
                    let co_local = self.co_local.entry(*stat).or_insert(local);
                    *co_local = (*co_local).min(local);
                }
            }
            let Some(name) = modifier.name.and_then(|name| tables.text(name)) else {
                continue;
            };
            let entry = self.names.entry(name.into()).or_default();
            entry.extend(stats);
            entry.sort_unstable();
            entry.dedup();
        }
    }
}

fn rule(condition: &Condition, handlers: &[Text], tables: &Tables) -> Rule {
    let mut negate = false;
    let mut rescaled = false;
    for handler in handlers.iter().filter_map(|h| tables.text(*h)) {
        match handler {
            "negate" => negate = !negate,
            "negate_and_double" => {
                negate = !negate;
                rescaled = true;
            }
            _ => rescaled = true,
        }
    }
    Rule {
        min: condition.min,
        max: condition.max,
        outside: condition.negated,
        negate,
        rescaled,
    }
}
