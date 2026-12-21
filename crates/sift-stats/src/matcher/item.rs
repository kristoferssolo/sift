//! Matching every modifier of a parsed item, joining multi-line stats

use sift_item::{Item, ModLine, ModSource, Modifier, Roll, Section};

use crate::{
    Context,
    matcher::{StatIndex, StatMatch, Unmatched, key},
};

/// One stat of an item: its source, its clipboard lines and the match
#[derive(Clone, Debug, PartialEq)]
pub struct ItemStat<'i> {
    pub source: ModSource,
    /// Stat lines joined with `\n`, with advanced copy ranges
    pub text: String,
    pub outcome: Result<StatMatch<'i>, Unmatched<'i>>,
}

/// A stat line with its modifier and precomputed key
struct Keyed<'a> {
    modifier: usize,
    owner: &'a Modifier,
    line: &'a ModLine,
    key: String,
    numbers: Vec<Roll>,
}

impl StatIndex {
    /// Match every stat line of an item; reminder lines are skipped
    ///
    /// The item's game, class and modifier headers form the context. A
    /// template that spans several lines is tried, longest first, before
    /// the line on its own. Advanced copies join lines only within one
    /// modifier; basic copies join consecutive lines of one source.
    #[must_use]
    pub fn match_item(&self, item: &Item) -> Vec<ItemStat<'_>> {
        let mut stats = Vec::new();
        let base = Context {
            game: item.game(),
            source: ModSource::Explicit,
            class: item.class(),
            name: None,
            rarity: item.rarity(),
        };
        for section in item.sections() {
            if let Section::Modifiers(modifiers) = section {
                self.match_section(modifiers, &base, &mut stats);
            }
        }
        stats
    }

    fn match_section<'i>(
        &'i self,
        modifiers: &[Modifier],
        base: &Context<'_>,
        stats: &mut Vec<ItemStat<'i>>,
    ) {
        let lines: Vec<Keyed<'_>> = modifiers
            .iter()
            .enumerate()
            .flat_map(|(index, modifier)| {
                modifier
                    .lines()
                    .iter()
                    .filter(|line| !line.is_reminder())
                    .map(move |line| {
                        let (mut key, mut numbers) = (String::new(), Vec::new());
                        key::line(line.text(), &mut key, &mut numbers);
                        Keyed {
                            modifier: index,
                            owner: modifier,
                            line,
                            key,
                            numbers,
                        }
                    })
            })
            .collect();
        let mut rest = lines.as_slice();
        while let Some(first) = rest.first() {
            let context = Context {
                source: first.owner.source(),
                name: first.owner.header().and_then(sift_item::ModHeader::name),
                ..*base
            };
            let (taken, outcome) = self.match_lines(rest, &context);
            let (group, after) = rest.split_at(taken.clamp(1, rest.len()));
            stats.push(ItemStat {
                source: context.source,
                text: group
                    .iter()
                    .map(|line| line.line.text())
                    .collect::<Vec<_>>()
                    .join("\n"),
                outcome,
            });
            rest = after;
        }
    }

    /// Match the longest run of lines from the start of `lines` that a
    /// multi-line template accepts, falling back to the first line alone
    fn match_lines<'i>(
        &'i self,
        lines: &[Keyed<'_>],
        context: &Context<'_>,
    ) -> (usize, Result<StatMatch<'i>, Unmatched<'i>>) {
        let Some(first) = lines.first() else {
            return (0, Err(Unmatched::Unknown));
        };
        let longest = self
            .continuation(&first.key)
            .unwrap_or(1)
            .min(joinable(lines));
        for count in (2..=longest).rev() {
            let Some(run) = lines.get(..count) else {
                continue;
            };
            let key = run
                .iter()
                .map(|line| line.key.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let numbers: Vec<Roll> = run
                .iter()
                .flat_map(|line| line.numbers.iter().copied())
                .collect();
            match self.resolve(&key, &numbers, context) {
                Err(Unmatched::Unknown) => {}
                outcome => return (count, outcome),
            }
        }
        (1, self.resolve(&first.key, &first.numbers, context))
    }
}

/// How many lines from the start may form one stat
fn joinable(lines: &[Keyed<'_>]) -> usize {
    let Some(first) = lines.first() else {
        return 0;
    };
    let basic = first.owner.header().is_none();
    let source = first.owner.source();
    lines
        .iter()
        .take_while(|line| {
            line.modifier == first.modifier
                || (basic && line.owner.header().is_none() && line.owner.source() == source)
        })
        .count()
}
