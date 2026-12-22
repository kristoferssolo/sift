//! The mod list: each stat's lines and its bounds as typed, next to the
//! query that filters by them

use sift_trade::{Range, StatFilter, TradeQuery};

use crate::tabs::price::{
    bounds::{Bounds, Side, Unusable},
    line::{ModLine, add_up},
};

/// What the user did to one mod
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModChange {
    /// Use the mod in the search or leave it out
    Toggle,
    /// The field of a bound got the keyboard, so its edit begins
    Focus(Side),
    /// A bound as typed so far
    Type(Side, String),
    /// Move a bound by this many steps
    Step(Side, i32),
    /// Undo the edit of the focused field
    Cancel,
}

/// One stat filter of the card
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModRow {
    /// Usually one line; a stat such as a flask's double immunity has more
    pub(super) lines: Vec<ModLine>,
    pub(super) bounds: Bounds,
    /// Whether the mod has a number to put bounds on, unlike an influence
    pub(super) rolls: bool,
}

impl ModRow {
    fn new(stat: &StatFilter) -> Self {
        let mut lines = ModLine::all(&stat.text);
        if let Some(sum) = stat.value {
            add_up(&mut lines, sum);
        }
        Self {
            lines,
            bounds: Bounds::new(stat.range, &stat.text),
            rolls: stat.value.is_some(),
        }
    }
}

/// A bound's field and how its mod was before the edit
#[derive(Clone, Debug, PartialEq, Eq)]
struct Edit {
    index: usize,
    side: Side,
    text: String,
    enabled: bool,
}

/// The mods of one item
///
/// The rows hold what shows; every change also goes to the stats of the
/// query, which the list is always given with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModList {
    /// One row per stat filter of the query, in the same order
    rows: Vec<ModRow>,
    /// The lines of each of the query's unmatched stats, in the same order
    unsearchable: Vec<Vec<ModLine>>,
    /// The edit that Escape undoes
    edit: Option<Edit>,
}

impl ModList {
    pub(super) fn new(query: &TradeQuery) -> Self {
        let unmatched = query.unmatched.iter();
        Self {
            rows: query.stats.iter().map(ModRow::new).collect(),
            unsearchable: unmatched.map(|stat| ModLine::all(&stat.text)).collect(),
            edit: None,
        }
    }

    /// Apply a change of the mod at `index` to its row and to `query`
    ///
    /// Changing a bound turns its mod on.
    pub(super) fn change(&mut self, query: &mut TradeQuery, index: usize, change: ModChange) {
        let Some((stat, row)) = query.stats.get_mut(index).zip(self.rows.get_mut(index)) else {
            return;
        };
        match change {
            ModChange::Toggle => stat.enabled = !stat.enabled,
            ModChange::Focus(side) => {
                self.edit = Some(Edit {
                    index,
                    side,
                    text: row.bounds.text(side).to_owned(),
                    enabled: stat.enabled,
                });
            }
            ModChange::Type(side, text) => stat.enabled |= row.bounds.set(side, &text),
            ModChange::Step(side, steps) => {
                stat.enabled |= row.bounds.step(side, steps, stat.value);
            }
            ModChange::Cancel => {
                if let Some(edit) = self.edit.as_ref().filter(|edit| edit.index == index) {
                    row.bounds.text_mut(edit.side).clone_from(&edit.text);
                    stat.enabled = edit.enabled;
                }
            }
        }
        // The query stays valid: `unusable` keeps a search from using a mod
        // whose text is no range
        stat.range = row.bounds.range().unwrap_or_else(|_| Range::default());
    }

    /// Keep the edit in progress: Escape now undoes only what follows
    pub(super) fn commit(&mut self, query: &TradeQuery) {
        let Some(edit) = &mut self.edit else {
            return;
        };
        if let Some((stat, row)) = query.stats.get(edit.index).zip(self.rows.get(edit.index)) {
            row.bounds.text(edit.side).clone_into(&mut edit.text);
            edit.enabled = stat.enabled;
        }
    }

    /// Why the search the rows show cannot run, if a mod it uses has bounds
    /// that are no range
    pub(super) fn unusable(&self, query: &TradeQuery) -> Option<Unusable> {
        let mut used = query.stats.iter().zip(&self.rows);
        used.find_map(|(stat, row)| row.bounds.range().err().filter(|_| stat.enabled))
    }

    /// Every mod in the item's order, with its state in `query`
    pub(super) fn entries<'a>(
        &'a self,
        query: &'a TradeQuery,
    ) -> impl Iterator<Item = ModEntry<'a>> {
        (0..=self.rows.len()).flat_map(move |index| {
            let ignored = query
                .unmatched
                .iter()
                .zip(&self.unsearchable)
                .filter(move |(stat, _)| stat.position == index)
                .map(|(_, lines)| ModEntry::Unsearchable(lines));
            let filter = query
                .stats
                .get(index)
                .zip(self.rows.get(index))
                .map(|(stat, row)| ModEntry::Filter {
                    index,
                    included: stat.enabled,
                    row,
                    edited: self.edited(index, stat, row),
                });
            ignored.chain(filter)
        })
    }

    /// The bound of the mod at `index` whose edit changed something
    fn edited(&self, index: usize, stat: &StatFilter, row: &ModRow) -> Option<Side> {
        let edit = self.edit.as_ref().filter(|edit| edit.index == index)?;
        let changed = edit.enabled != stat.enabled || edit.text != row.bounds.text(edit.side);
        changed.then_some(edit.side)
    }
}

/// One entry of the mod list
#[derive(Clone, Copy, Debug)]
pub(super) enum ModEntry<'a> {
    /// A stat the search can filter by
    Filter {
        /// Index into the query's stats
        index: usize,
        included: bool,
        row: &'a ModRow,
        /// The bound with an edit to undo
        edited: Option<Side>,
    },
    /// A mod the search ignores, because it matches no single trade stat
    Unsearchable(&'a [ModLine]),
}

#[cfg(test)]
mod tests {
    use std::fs;

    use sift_core::price_check::GameData;
    use sift_game::Game;
    use sift_item::{Modifier, Section};

    use super::*;

    const FLASK: &str =
        include_str!("../../../../sift-item/tests/fixtures/poe1/magic-life-flask-advanced.txt");

    /// The flask's query and mods; the first mod is a negative roll
    fn flask() -> (TradeQuery, ModList) {
        let data = GameData::baseline(Game::Poe1).unwrap();
        let query = data.prepare(FLASK).unwrap().query;
        let mods = ModList::new(&query);
        (query, mods)
    }

    #[test]
    fn a_changed_bound_turns_its_mod_on() {
        let changes = [
            ModChange::Type(Side::Min, "-60".to_owned()),
            ModChange::Type(Side::Max, "-40".to_owned()),
            ModChange::Type(Side::Min, String::new()),
            ModChange::Step(Side::Min, 1),
            ModChange::Step(Side::Max, -1),
        ];
        for change in changes {
            let (mut query, mut mods) = flask();
            mods.change(&mut query, 0, ModChange::Toggle);
            assert!(!query.stats[0].enabled);
            mods.change(&mut query, 0, ModChange::Focus(Side::Min));
            assert!(!query.stats[0].enabled, "focus alone changes nothing");
            mods.change(&mut query, 0, change.clone());
            assert!(query.stats[0].enabled, "{change:?}");
        }
        let (mut query, mut mods) = flask();
        mods.change(&mut query, 0, ModChange::Toggle);
        let refused = ModChange::Type(Side::Min, "abc".to_owned());
        mods.change(&mut query, 0, refused);
        assert!(!query.stats[0].enabled, "nothing changed");
    }

    #[test]
    fn unusable_text_stays_and_blocks_only_while_its_mod_is_on() {
        let (mut query, mut mods) = flask();
        let min = query.stats[0].range.min;
        mods.change(&mut query, 0, ModChange::Type(Side::Max, "-90".to_owned()));
        assert_eq!(mods.unusable(&query), Some(Unusable::Inverted));
        assert_eq!(mods.rows[0].bounds.max, "-90");
        assert!(query.to_body().is_ok(), "the query itself stays valid");
        mods.change(&mut query, 0, ModChange::Toggle);
        assert_eq!(mods.unusable(&query), None);
        mods.change(&mut query, 0, ModChange::Type(Side::Max, "-9".to_owned()));
        assert_eq!(mods.unusable(&query), None);
        let expected = Range {
            min,
            max: Some(-9.0),
        };
        assert_eq!(query.stats[0].range, expected);
    }

    #[test]
    fn cancel_restores_the_bound_and_the_mod() {
        let (mut query, mut mods) = flask();
        mods.change(&mut query, 1, ModChange::Toggle);
        let before = (query.clone(), mods.rows.clone());
        mods.change(&mut query, 1, ModChange::Focus(Side::Min));
        mods.change(&mut query, 1, ModChange::Type(Side::Min, "9".to_owned()));
        mods.change(&mut query, 1, ModChange::Step(Side::Min, 1));
        let edited = |mods: &ModList, query: &TradeQuery| {
            mods.entries(query).any(|entry| {
                matches!(
                    entry,
                    ModEntry::Filter {
                        edited: Some(Side::Min),
                        index: 1,
                        ..
                    }
                )
            })
        };
        assert!(edited(&mods, &query));
        mods.change(&mut query, 1, ModChange::Cancel);
        assert!(!edited(&mods, &query), "nothing is left to undo");
        assert_eq!((query, mods.rows), before);
    }

    #[test]
    fn a_search_keeps_the_edit_before_it() {
        let (mut query, mut mods) = flask();
        mods.change(&mut query, 1, ModChange::Focus(Side::Min));
        mods.change(&mut query, 1, ModChange::Type(Side::Min, "100".to_owned()));
        mods.commit(&query);
        mods.change(&mut query, 1, ModChange::Type(Side::Min, "50".to_owned()));
        mods.change(&mut query, 1, ModChange::Cancel);
        assert_eq!(query.stats[1].range.min, Some(100.0));
    }

    #[test]
    fn every_mod_of_every_fixture_item_is_on_its_card() {
        let mut mods = 0_usize;
        for (game, dir) in [(Game::Poe1, "poe1"), (Game::Poe2, "poe2")] {
            let data = GameData::baseline(game).unwrap();
            let root = env!("CARGO_MANIFEST_DIR");
            let dir = format!("{root}/../sift-item/tests/fixtures/{dir}");
            for file in fs::read_dir(dir).unwrap() {
                let path = file.unwrap().path();
                let card = data.prepare(&fs::read_to_string(&path).unwrap()).unwrap();
                let list = ModList::new(&card.query);
                for (stat, row) in card.query.stats.iter().zip(&list.rows) {
                    let shown = row.bounds.range();
                    assert_eq!(shown, Ok(stat.range), "{}: {}", path.display(), stat.text);
                }
                let shown: Vec<&str> = list
                    .entries(&card.query)
                    .flat_map(|entry| match entry {
                        ModEntry::Filter { row, .. } => row.lines.as_slice(),
                        ModEntry::Unsearchable(lines) => lines,
                    })
                    .map(|line| line.text.as_str())
                    .collect();
                for section in card.item.sections() {
                    let Section::Modifiers(modifiers) = section else {
                        continue;
                    };
                    let lines = modifiers.iter().flat_map(Modifier::lines);
                    for line in lines.filter(|line| !line.is_reminder()) {
                        // Lines of one stat show once, with the sum of their rolls
                        let [line] = ModLine::all(line.text()).try_into().unwrap();
                        assert!(
                            shown.contains(&line.text.as_str()),
                            "{}: {}",
                            path.display(),
                            line.text
                        );
                        mods += 1;
                    }
                }
            }
        }
        assert!(mods > 100, "only {mods} mods checked");
    }
}
