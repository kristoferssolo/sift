//! Signs and conditions of the numbers in a matched line

use sift_item::Roll;

use crate::matcher::{
    index::{Rule, Variant},
    key::Slot,
};

/// Rolls in stat order, signed as `target` shows them
///
/// `shown` is the variant that rendered the line. Without a `target` the
/// rolls are the stat values themselves.
pub(super) fn stat_rolls(shown: &Variant, target: Option<&Variant>, numbers: &[Roll]) -> Vec<Roll> {
    let mut rolls: Vec<(usize, Roll)> = shown
        .slots
        .iter()
        .zip(numbers)
        .filter_map(|(slot, roll)| match slot {
            Slot::Literal(_) => None,
            Slot::Stat { index, .. } => {
                let from = negated(shown, *index).unwrap_or_default();
                let to = target.and_then(|t| negated(t, *index)).unwrap_or_default();
                Some((*index, flip(*roll, from != to)))
            }
        })
        .collect();
    rolls.sort_by_key(|(index, _)| *index);
    rolls.dedup_by_key(|(index, _)| *index);
    rolls.into_iter().map(|(_, roll)| roll).collect()
}

/// Whether the variant shows stat `index` as its negated value
fn negated(variant: &Variant, index: usize) -> Option<bool> {
    variant.slots.iter().find_map(|slot| match slot {
        Slot::Stat { index: i, negative } if *i == index => {
            Some(*negative != variant.rules.get(index).is_some_and(|r| r.negate))
        }
        _ => None,
    })
}

fn flip(roll: Roll, negate: bool) -> Roll {
    if !negate {
        return roll;
    }
    Roll {
        value: -roll.value,
        min: roll.max.map(|max| -max),
        max: roll.min.map(|min| -min),
    }
}

/// Every stat value shown in the line meets its variant condition
pub(super) fn conditions_hold(variant: &Variant, numbers: &[Roll]) -> bool {
    variant
        .slots
        .iter()
        .zip(numbers)
        .all(|(slot, roll)| match slot {
            Slot::Literal(_) => true,
            Slot::Stat { index, negative } => variant
                .rules
                .get(*index)
                .is_none_or(|rule| holds(rule, flip(*roll, *negative != rule.negate).value)),
        })
}

fn holds(rule: &Rule, value: f64) -> bool {
    if rule.rescaled {
        return true;
    }
    let bound = |bound: i64| i32::try_from(bound).ok().map(f64::from);
    let (Some(min), Some(max)) = (
        rule.min.map_or(Some(f64::NEG_INFINITY), bound),
        rule.max.map_or(Some(f64::INFINITY), bound),
    ) else {
        return true;
    };
    (min..=max).contains(&value) != rule.outside
}
