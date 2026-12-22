//! Changed lines between two versions of a filter

use crate::syntax::Document;

/// Neighbouring lines that differ between the saved and the edited filter
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk<'d> {
    /// 1-based line of the saved filter where `removed` starts
    pub saved_line: usize,
    /// 1-based line of the edited filter where `added` starts
    pub edited_line: usize,
    /// Lines with their endings, which can be all that differs
    pub removed: Vec<&'d str>,
    pub added: Vec<&'d str>,
}

/// Changed lines past which the diff reports one hunk instead of searching
/// for the smallest set; the search needs memory for its square
const SEARCH_LIMIT: usize = 1024;

/// Smallest set of changed lines, by Myers' greedy algorithm
pub(super) fn hunks<'d>(saved: &'d Document, edited: &'d Document) -> Vec<Hunk<'d>> {
    let (old, new) = (full_lines(saved), full_lines(edited));
    let prefix = common(old.iter(), new.iter());
    let old_rest = old.get(prefix..).unwrap_or_default();
    let new_rest = new.get(prefix..).unwrap_or_default();
    let suffix = common(old_rest.iter().rev(), new_rest.iter().rev());
    let trim = |rest: &[&'d str]| {
        let end = rest.len().saturating_sub(suffix);
        rest.get(..end).unwrap_or_default().to_vec()
    };
    let (old, new) = (trim(old_rest), trim(new_rest));

    let script = script(&old, &new)
        .unwrap_or_else(|| [vec![Op::Remove; old.len()], vec![Op::Add; new.len()]].concat());
    let mut hunks: Vec<Hunk<'d>> = Vec::new();
    let (mut x, mut y) = (0_usize, 0_usize);
    let mut open = false;
    for op in script {
        if op == Op::Keep {
            open = false;
        } else {
            if !open {
                hunks.push(Hunk {
                    saved_line: prefix.saturating_add(x).saturating_add(1),
                    edited_line: prefix.saturating_add(y).saturating_add(1),
                    removed: Vec::new(),
                    added: Vec::new(),
                });
                open = true;
            }
            if let Some(hunk) = hunks.last_mut() {
                match op {
                    Op::Remove => hunk.removed.extend(old.get(x)),
                    _ => hunk.added.extend(new.get(y)),
                }
            }
        }
        if op != Op::Add {
            x = x.saturating_add(1);
        }
        if op != Op::Remove {
            y = y.saturating_add(1);
        }
    }
    hunks
}

fn full_lines(document: &Document) -> Vec<&str> {
    let text = document.text();
    document
        .lines()
        .map(|line| line.full_span())
        .filter_map(|span| text.get(span.start..span.end))
        .collect()
}

fn common<'a, T: PartialEq + 'a>(
    a: impl Iterator<Item = &'a T>,
    b: impl Iterator<Item = &'a T>,
) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Keep,
    Remove,
    Add,
}

/// Lines of `new` consumed when `x` lines of `old` are, after `changes`
/// changes of which `removals` are removals
const fn row(x: usize, changes: usize, removals: usize) -> usize {
    let additions = changes.saturating_sub(removals);
    x.saturating_add(additions).saturating_sub(removals)
}

/// Best start for a diagonal: one change past its better neighbour
///
/// `reached[removals]` holds the furthest line of `old` for one change less.
fn step(
    reached: &[Option<usize>],
    size: (usize, usize),
    changes: usize,
    removals: usize,
) -> Option<(usize, Op)> {
    let at = |index: usize| reached.get(index).copied().flatten();
    let remove = removals
        .checked_sub(1)
        .and_then(at)
        .map(|x| (x.saturating_add(1), Op::Remove))
        .filter(|(x, _)| *x <= size.0);
    let add = at(removals)
        .map(|x| (x, Op::Add))
        .filter(|(x, _)| row(*x, changes, removals) <= size.1);
    match (remove, add) {
        (Some(remove), Some(add)) if add.0 > remove.0 => Some(add),
        (remove, add) => remove.or(add),
    }
}

/// Edit script from `old` to `new`; `None` past [`SEARCH_LIMIT`] changes
fn script(old: &[&str], new: &[&str]) -> Option<Vec<Op>> {
    let size = (old.len(), new.len());
    let matching = |x: usize, y: usize| {
        let (old, new) = (old.get(x..), new.get(y..));
        common(
            old.unwrap_or_default().iter(),
            new.unwrap_or_default().iter(),
        )
    };
    let mut trace = vec![vec![Some(matching(0, 0))]];
    let mut found = (size == (0, 0)).then_some((0, 0));
    while found.is_none() {
        let changes = trace.len();
        if changes > SEARCH_LIMIT {
            return None;
        }
        let previous = trace.last()?;
        let reached: Vec<Option<usize>> = (0..=changes)
            .map(|removals| {
                let (x, _) = step(previous, size, changes, removals)?;
                Some(x.saturating_add(matching(x, row(x, changes, removals))))
            })
            .collect();
        found = reached
            .iter()
            .enumerate()
            .filter(|(_, x)| **x == Some(size.0))
            .map(|(removals, _)| (changes, removals))
            .find(|(changes, removals)| row(size.0, *changes, *removals) == size.1);
        trace.push(reached);
    }

    let (mut changes, mut removals) = found?;
    let mut end = size.0;
    let mut script = Vec::new();
    while changes > 0 {
        changes = changes.saturating_sub(1);
        let previous = trace.get(changes)?;
        let (start, op) = step(previous, size, changes.saturating_add(1), removals)?;
        script.extend(vec![Op::Keep; end.saturating_sub(start)]);
        script.push(op);
        if op == Op::Remove {
            removals = removals.saturating_sub(1);
        }
        end = previous.get(removals).copied().flatten()?;
    }
    script.extend(vec![Op::Keep; end]);
    script.reverse();
    Some(script)
}

#[cfg(test)]
mod tests {
    use proptest::{collection::vec, prelude::*, sample::select};
    use sift_game::Game;

    use super::*;

    fn lines(max: usize) -> impl Strategy<Value = Vec<&'static str>> {
        vec(select(vec!["a", "b", "c", ""]), 0..max)
    }

    fn document(lines: &[&str]) -> Document {
        Document::parse(lines.join("\n"), Game::Poe1)
    }

    /// Fewest removed and added lines, by trying every choice
    fn distance(old: &[&str], new: &[&str]) -> usize {
        match (old.split_first(), new.split_first()) {
            (Some((a, old)), Some((b, new))) if a == b => distance(old, new),
            (Some((_, old_rest)), Some((_, new_rest))) => distance(old_rest, new)
                .min(distance(old, new_rest))
                .saturating_add(1),
            _ => old.len().max(new.len()),
        }
    }

    proptest! {
        #[test]
        fn hunks_patch_the_saved_lines_with_the_fewest_changes(
            old in lines(9),
            new in lines(9),
        ) {
            let (saved, edited) = (document(&old), document(&new));
            let hunks = hunks(&saved, &edited);
            let mut patched = full_lines(&saved);
            for hunk in hunks.iter().rev() {
                let start = hunk.saved_line.saturating_sub(1);
                let end = start.saturating_add(hunk.removed.len());
                let removed: Vec<_> = patched.splice(start..end, hunk.added.clone()).collect();
                prop_assert_eq!(&removed, &hunk.removed);
                let added: Vec<_> = full_lines(&edited)
                    .into_iter()
                    .skip(hunk.edited_line.saturating_sub(1))
                    .take(hunk.added.len())
                    .collect();
                prop_assert_eq!(&added, &hunk.added);
            }
            prop_assert_eq!(&patched, &full_lines(&edited));
            let changed: usize = hunks
                .iter()
                .flat_map(|hunk| [hunk.removed.len(), hunk.added.len()])
                .sum();
            prop_assert_eq!(changed, distance(&full_lines(&saved), &full_lines(&edited)));
        }
    }

    #[test]
    fn rewritten_files_fall_back_to_one_hunk() {
        let old = document(&["a"; SEARCH_LIMIT]);
        let new = document(&["b"; SEARCH_LIMIT]);
        let hunks = hunks(&old, &new);
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].removed.len(), SEARCH_LIMIT);
        assert_eq!(hunks[0].added.len(), SEARCH_LIMIT);
    }
}
