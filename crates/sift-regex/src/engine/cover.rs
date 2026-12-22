//! Cheapest set of fragments that covers a set of documents

use std::collections::HashMap;

use crate::engine::bits::Bits;

/// Branches tried before settling for the best set so far. Selections of a
/// few modifiers finish far below it
const BUDGET: u32 = 20_000;

#[derive(Clone, Debug)]
pub(super) struct Candidate<'a> {
    pub(super) text: &'a str,
    /// Wanted documents the text matches
    pub(super) covers: Bits,
}

impl Candidate<'_> {
    /// Characters the text adds, with the `|` in front of the next one
    const fn cost(&self) -> usize {
        self.text.len().saturating_add(1)
    }
}

/// Cheapest candidates that together cover `target`, or `None` when some of
/// it is covered by none
///
/// The result is the cheapest possible unless the search runs out of budget.
pub(super) fn cheapest<'a>(candidates: Vec<Candidate<'a>>, target: &Bits) -> Option<Vec<&'a str>> {
    let candidates = undominated(candidates);
    let mut out = Vec::new();
    for part in independent(target, &candidates)? {
        let mut own: Vec<&Candidate<'a>> = candidates
            .iter()
            .filter(|c| c.covers.intersects(&part))
            .collect();
        own.sort_by_key(|c| (c.cost(), c.text));
        let greedy = greedy(&own, &part);
        let mut search = Search {
            candidates: &own,
            best_cost: greedy.iter().map(|c| c.cost()).sum(),
            best: greedy,
            chosen: Vec::new(),
            budget: BUDGET,
        };
        search.branch(&part, 0);
        out.extend(search.best.iter().map(|c| c.text));
    }
    out.sort_by_key(|text| (text.len(), *text));
    Some(out)
}

/// Drop candidates that another one replaces at no extra cost
fn undominated(candidates: Vec<Candidate<'_>>) -> Vec<Candidate<'_>> {
    let mut best: HashMap<Bits, &str> = HashMap::new();
    for candidate in candidates {
        let kept = best.entry(candidate.covers).or_insert(candidate.text);
        if (candidate.text.len(), candidate.text) < (kept.len(), *kept) {
            *kept = candidate.text;
        }
    }
    let mut sorted: Vec<Candidate<'_>> = best
        .into_iter()
        .map(|(covers, text)| Candidate { text, covers })
        .collect();
    sorted.sort_by_key(|c| (c.cost(), std::cmp::Reverse(c.covers.count()), c.text));
    let mut out: Vec<Candidate<'_>> = Vec::new();
    for candidate in sorted {
        if !out
            .iter()
            .any(|kept| candidate.covers.is_subset(&kept.covers))
        {
            out.push(candidate);
        }
    }
    out
}

/// Split `target` into parts that share no candidate, so each can be solved
/// alone
fn independent(target: &Bits, candidates: &[Candidate<'_>]) -> Option<Vec<Bits>> {
    let mut parts: Vec<Bits> = Vec::new();
    let mut covered = target.clone();
    for candidate in candidates {
        covered.remove_all(&candidate.covers);
        let mut joined = candidate.covers.clone();
        parts.retain(|part| {
            let shared = part.intersects(&joined);
            if shared {
                joined.union_with(part);
            }
            !shared
        });
        parts.push(joined);
    }
    covered.is_empty().then_some(parts)
}

/// Repeatedly take the candidate with the lowest cost per new document
fn greedy<'c, 'a>(candidates: &[&'c Candidate<'a>], target: &Bits) -> Vec<&'c Candidate<'a>> {
    let mut left = target.clone();
    let mut out = Vec::new();
    while !left.is_empty() {
        let next = candidates
            .iter()
            .filter_map(|c| {
                let new = c.covers.intersection(&left).count();
                (new > 0).then_some((*c, new))
            })
            .min_by(|(a, new_a), (b, new_b)| {
                // Compare cost / new without fractions
                let rate = |c: &Candidate<'_>, new: u32| {
                    u64::try_from(c.cost())
                        .unwrap_or(u64::MAX)
                        .saturating_mul(u64::from(new))
                };
                rate(a, *new_b).cmp(&rate(b, *new_a))
            });
        let Some((next, _)) = next else { break };
        left.remove_all(&next.covers);
        out.push(next);
    }
    out
}

struct Search<'s, 'c, 'a> {
    candidates: &'s [&'c Candidate<'a>],
    best: Vec<&'c Candidate<'a>>,
    best_cost: usize,
    chosen: Vec<&'c Candidate<'a>>,
    budget: u32,
}

impl Search<'_, '_, '_> {
    /// Cover `left` on top of the chosen candidates, which cost `cost`
    fn branch(&mut self, left: &Bits, cost: usize) {
        // Branch on the document with the fewest ways to cover it
        let hardest = left.iter().min_by_key(|document| {
            self.candidates
                .iter()
                .filter(|c| c.covers.contains(*document))
                .count()
        });
        let Some(document) = hardest else {
            if cost < self.best_cost {
                self.best_cost = cost;
                self.best.clone_from(&self.chosen);
            }
            return;
        };
        for candidate in self.candidates {
            let total = cost.saturating_add(candidate.cost());
            // Candidates are sorted by cost, so no later one fits either
            if total >= self.best_cost || self.budget == 0 {
                return;
            }
            if !candidate.covers.contains(document) {
                continue;
            }
            self.budget = self.budget.saturating_sub(1);
            let mut rest = left.clone();
            rest.remove_all(&candidate.covers);
            self.chosen.push(candidate);
            self.branch(&rest, total);
            self.chosen.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::{collection::vec, prelude::*};

    use super::*;

    fn bits(items: impl IntoIterator<Item = usize>) -> Bits {
        let mut bits = Bits::new(8);
        for item in items {
            bits.insert(item);
        }
        bits
    }

    const TEXTS: [&str; 10] = [
        "aaa", "bbb", "cccc", "dddd", "eeeee", "fffff", "gggggg", "hhhhhh", "iiiiiii", "jjjjjjjj",
    ];

    /// Cost of the cheapest cover, by trying every combination
    fn exhaustive(candidates: &[Candidate<'_>], target: &Bits) -> Option<usize> {
        (0_u32..1 << candidates.len())
            .filter_map(|choice| {
                let mut left = target.clone();
                let mut cost = 0_usize;
                for (at, candidate) in candidates.iter().enumerate() {
                    if choice & (1 << at) != 0 {
                        left.remove_all(&candidate.covers);
                        cost = cost.saturating_add(candidate.cost());
                    }
                }
                left.is_empty().then_some(cost)
            })
            .min()
    }

    proptest! {
        #[test]
        fn covers_are_the_cheapest(
            sets in vec(vec(0_usize..8, 1..4), 1..10),
            target in vec(0_usize..8, 1..8),
        ) {
            let target = bits(target);
            let candidates: Vec<Candidate<'_>> = TEXTS
                .iter()
                .zip(sets)
                .map(|(text, set)| Candidate { text, covers: bits(set).intersection(&target) })
                .filter(|c| !c.covers.is_empty())
                .collect();
            let expected = exhaustive(&candidates, &target);
            let found = cheapest(candidates, &target)
                .map(|texts| texts.iter().map(|text| text.len().saturating_add(1)).sum::<usize>());
            prop_assert_eq!(found, expected);
        }
    }
}
