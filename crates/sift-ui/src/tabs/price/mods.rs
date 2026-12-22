//! The mod list as plain values: each stat's lines and its bounds as typed

use sift_trade::{StatFilter, TradeQuery};

use crate::tabs::price::text::number;

/// One line of mod text
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModLine {
    /// The emphasised roll, such as `+143`
    pub(super) value: Option<String>,
    /// The stat without its roll, such as `to Evasion Rating`
    pub(super) text: String,
}

impl ModLine {
    /// The lines of one stat's text
    pub(super) fn all(text: &str) -> Vec<Self> {
        text.lines().map(Self::new).collect()
    }

    /// `+143(124-151) to Evasion Rating` as `+143` and `to Evasion Rating`;
    /// a line that starts with no roll keeps its text
    fn new(line: &str) -> Self {
        let line = without_ranges(line);
        if let Some((value, rest)) = split_number(&line)
            && let Some(rest) = rest.strip_prefix(' ')
        {
            return Self {
                value: Some(value.to_owned()),
                text: rest.to_owned(),
            };
        }
        Self {
            value: None,
            text: line,
        }
    }
}

/// One stat filter of the card, with the edit buffers of its bounds
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModRow {
    /// Usually one line; a stat such as a flask's double immunity has more
    pub(super) lines: Vec<ModLine>,
    /// The minimum bound as typed; starts from the query
    pub(super) min: String,
    /// The maximum bound as typed; starts from the query
    pub(super) max: String,
}

impl ModRow {
    pub(super) fn new(stat: &StatFilter) -> Self {
        let mut lines = ModLine::all(&stat.text);
        if let Some(sum) = stat.value {
            add_up(&mut lines, sum);
        }
        Self {
            lines,
            min: stat.range.min.map_or_else(String::new, number),
            max: stat.range.max.map_or_else(String::new, number),
        }
    }
}

/// The mods of one item, next to the query that filters by them
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModList {
    /// One row per stat filter of the query, in the same order
    pub(super) rows: Vec<ModRow>,
    /// The lines of each of the query's unmatched stats, in the same order
    unsearchable: Vec<Vec<ModLine>>,
}

impl ModList {
    pub(super) fn new(query: &TradeQuery) -> Self {
        let unmatched = query.unmatched.iter();
        Self {
            rows: query.stats.iter().map(ModRow::new).collect(),
            unsearchable: unmatched.map(|stat| ModLine::all(&stat.text)).collect(),
        }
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
                });
            ignored.chain(filter)
        })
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
    },
    /// A mod the search ignores, because it matches no single trade stat
    Unsearchable(&'a [ModLine]),
}

/// Replace a stat rolled by several modifiers, such as two lines of fire
/// resistance, by one line with its `sum`
///
/// Lines that differ in more than their leading roll all stay: they are one
/// stat of several lines, or say more than their sum.
fn add_up(lines: &mut Vec<ModLine>, sum: f64) {
    let [first, rest @ ..] = lines.as_mut_slice() else {
        return;
    };
    let Some(value) = &first.value else {
        return;
    };
    let same = |line: &ModLine| line.value.is_some() && line.text == first.text;
    if !rest.is_empty() && rest.iter().all(same) {
        first.value = Some(resign(value, sum));
        lines.truncate(1);
    }
}

/// A leading number with its sign and percent sign, and the rest
fn split_number(text: &str) -> Option<(&str, &str)> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let digits = unsigned
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(unsigned.len());
    if digits == 0 || !unsigned.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let sign = text.len().checked_sub(unsigned.len())?;
    let mut end = sign.checked_add(digits)?;
    if text.get(end..)?.starts_with('%') {
        end = end.checked_add(1)?;
    }
    text.split_at_checked(end)
}

/// `line` without the `(min-max)` roll ranges of an advanced copy
fn without_ranges(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        let range = after
            .find(')')
            .and_then(|close| after.get(1..close).map(|inner| (inner, close)))
            .filter(|(inner, _)| is_range(inner) && before.ends_with(|c: char| c.is_ascii_digit()));
        if let Some((_, close)) = range {
            rest = after.get(close.saturating_add(1)..).unwrap_or_default();
        } else {
            out.push('(');
            rest = after.get(1..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

/// `124-151` or `7-7.9`
fn is_range(text: &str) -> bool {
    text.split_once('-')
        .is_some_and(|(low, high)| is_decimal(low) && is_decimal(high))
}

fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// `sum` written like `value`: with its leading `+` and trailing `%`
fn resign(value: &str, sum: f64) -> String {
    let plus = if value.starts_with('+') && sum >= 0.0 {
        "+"
    } else {
        ""
    };
    let percent = if value.ends_with('%') { "%" } else { "" };
    format!("{plus}{}{percent}", number(sum))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use sift_core::price_check::GameData;
    use sift_game::Game;
    use sift_item::{Modifier, Section};

    use super::*;

    #[test]
    fn mod_lines_split_into_roll_and_stat() {
        let cases = [
            (
                "+143(124-151) to Evasion Rating",
                Some("+143"),
                "to Evasion Rating",
            ),
            (
                "+8(7-10)% to all Elemental Resistances",
                Some("+8%"),
                "to all Elemental Resistances",
            ),
            (
                "Adds 10(1-16) to 273(239-300) Lightning Damage",
                None,
                "Adds 10 to 273 Lightning Damage",
            ),
            (
                "Leeches 7.59(7-7.9)% of Physical Damage as Mana",
                None,
                "Leeches 7.59% of Physical Damage as Mana",
            ),
            ("Has Shaper Influence", None, "Has Shaper Influence"),
            ("Gain (a-b) nothing", None, "Gain (a-b) nothing"),
        ];
        for (line, value, text) in cases {
            let got = ModLine::new(line);
            assert_eq!(got.value.as_deref(), value, "{line}");
            assert_eq!(got.text, text, "{line}");
        }
    }

    #[test]
    fn summed_values_keep_the_first_lines_decoration() {
        assert_eq!(resign("+20%", 45.0), "+45%");
        assert_eq!(resign("12", 30.0), "30");
    }

    #[test]
    fn only_equal_lines_of_plain_rolls_add_up() {
        let summed = |lines: &[&str], sum| {
            let mut lines: Vec<_> = lines.iter().copied().map(ModLine::new).collect();
            add_up(&mut lines, sum);
            lines
                .into_iter()
                .map(|line| format!("{} {}", line.value.unwrap_or_default(), line.text))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summed(
                &["+20% to Fire Resistance", "+25% to Fire Resistance"],
                45.0
            ),
            ["+45% to Fire Resistance"]
        );
        assert_eq!(
            summed(
                &["10% increased Attack Speed", "4% reduced Attack Speed"],
                6.0
            ),
            ["10% increased Attack Speed", "4% reduced Attack Speed"]
        );
        assert_eq!(
            summed(&["Adds 1 to 3 Fire Damage", "Adds 2 to 4 Fire Damage"], 5.0),
            [" Adds 1 to 3 Fire Damage", " Adds 2 to 4 Fire Damage"]
        );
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
