//! The min and max of a mod as typed, and the range they stand for

use sift_trade::Range;

use crate::tabs::price::text::{decimal, number};

/// The most characters a bound takes; more would neither fit nor mean
/// anything
const MAX_LENGTH: usize = 12;

/// One of a mod's two bounds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Min,
    Max,
}

/// Why typed bounds are no range to search for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unusable {
    /// Only part of a number, such as a lone minus sign
    Incomplete,
    /// The min is above the max
    Inverted,
}

/// The min and max of one mod, exactly as they show
///
/// The text is kept whatever it says, so no edit loses what the user typed;
/// [`Self::range`] tells whether it can be searched for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Bounds {
    pub(super) min: String,
    pub(super) max: String,
    /// The mod rolls in fractions, so a step is a tenth
    fractional: bool,
}

impl Bounds {
    /// The bounds of `range` for a mod that reads `text`
    pub(super) fn new(range: Range, text: &str) -> Self {
        let show = |bound: Option<f64>| bound.map_or_else(String::new, number);
        Self {
            min: show(range.min),
            max: show(range.max),
            fractional: has_fraction(text),
        }
    }

    pub(super) fn text(&self, side: Side) -> &str {
        match side {
            Side::Min => &self.min,
            Side::Max => &self.max,
        }
    }

    pub(super) const fn text_mut(&mut self, side: Side) -> &mut String {
        match side {
            Side::Min => &mut self.min,
            Side::Max => &mut self.max,
        }
    }

    /// Take `typed` as the text of one bound; returns whether it changed
    ///
    /// Text that cannot become a number is refused. A decimal comma turns
    /// into the point the search uses, and pasted decoration goes.
    pub(super) fn set(&mut self, side: Side, typed: &str) -> bool {
        let typed = typed.trim().trim_end_matches('%').replace(',', ".");
        let changed = begins_number(&typed) && typed != self.text(side);
        if changed {
            *self.text_mut(side) = typed;
        }
        changed
    }

    /// Move one bound by `steps`; returns whether it changed
    ///
    /// An empty bound starts at the item's own `roll`. Half-typed text
    /// stays, and so do the decimals the user typed.
    pub(super) fn step(&mut self, side: Side, steps: i32, roll: Option<f64>) -> bool {
        let per_unit = if self.fractional { 10.0 } else { 1.0 };
        let next = match parse(self.text(side)) {
            Err(_) => return false,
            Ok(Some(bound)) => bound + f64::from(steps) / per_unit,
            Ok(None) => {
                let roll = roll.unwrap_or_default() * per_unit;
                let start = match side {
                    Side::Min => roll.floor(),
                    Side::Max => roll.ceil(),
                };
                start / per_unit
            }
        };
        let next = decimal(next, decimals(self.text(side)).max(1));
        let changed = next != self.text(side);
        if changed {
            *self.text_mut(side) = next;
        }
        changed
    }

    /// The range to search for
    pub(super) fn range(&self) -> Result<Range, Unusable> {
        let (min, max) = (parse(&self.min)?, parse(&self.max)?);
        match (min, max) {
            (Some(min), Some(max)) if min > max => Err(Unusable::Inverted),
            _ => Ok(Range { min, max }),
        }
    }

    /// Whether the text of one bound is part of what makes them unusable
    pub(super) fn is_unusable(&self, side: Side) -> bool {
        match self.range() {
            Ok(_) => false,
            Err(Unusable::Incomplete) => parse(self.text(side)).is_err(),
            Err(Unusable::Inverted) => true,
        }
    }
}

/// How many decimals `text` has
fn decimals(text: &str) -> usize {
    text.split_once('.')
        .map_or(0, |(_, fraction)| fraction.len())
}

/// The number `text` stands for; empty text is an open bound
fn parse(text: &str) -> Result<Option<f64>, Unusable> {
    if text.is_empty() {
        return Ok(None);
    }
    let bound = text.parse::<f64>().map_err(|_| Unusable::Incomplete)?;
    // Adding zero turns -0 into 0
    Ok(Some(bound + 0.0))
}

/// Whether `text` is a number or the beginning of one: a sign, digits, a
/// point and more digits, each optional
fn begins_number(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    text.len() <= MAX_LENGTH && digits(whole) && digits(fraction)
}

/// Whether a number in `text` has decimals
fn has_fraction(text: &str) -> bool {
    text.as_bytes().windows(3).any(|part| match part {
        [before, b'.', after] => before.is_ascii_digit() && after.is_ascii_digit(),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn bounds(min: &str, max: &str) -> Bounds {
        Bounds {
            min: min.to_owned(),
            max: max.to_owned(),
            fractional: false,
        }
    }

    const fn range(min: Option<f64>, max: Option<f64>) -> Range {
        Range { min, max }
    }

    #[test]
    fn text_reads_as_the_range_it_shows() {
        for (min, max, expected) in [
            ("35", "", Ok(range(Some(35.0), None))),
            ("", "", Ok(range(None, None))),
            ("6.83", "7.5", Ok(range(Some(6.83), Some(7.5)))),
            ("-55", "-40", Ok(range(Some(-55.0), Some(-40.0)))),
            ("+5", "5.", Ok(range(Some(5.0), Some(5.0)))),
            (".5", "", Ok(range(Some(0.5), None))),
            ("-", "", Err(Unusable::Incomplete)),
            ("", ".", Err(Unusable::Incomplete)),
            ("40", "35", Err(Unusable::Inverted)),
            ("-40", "-55", Err(Unusable::Inverted)),
        ] {
            assert_eq!(bounds(min, max).range(), expected, "{min:?} to {max:?}");
        }
    }

    #[test]
    fn a_negative_zero_is_zero() {
        let min = bounds("-0", "").range().unwrap().min.unwrap();
        assert!(min.is_sign_positive());
    }

    #[test]
    fn typing_keeps_what_can_become_a_number() {
        let mut typed = bounds("35", "");
        for (text, shown) in [
            ("3", "3"),
            ("", ""),
            ("-", "-"),
            ("-1", "-1"),
            ("-1,", "-1."),
            ("-1,5", "-1.5"),
            ("-1.5.", "-1.5"),
            ("--1", "-1.5"),
            ("1e5", "-1.5"),
            ("NaN", "-1.5"),
            ("inf", "-1.5"),
            (" +42% ", "+42"),
            ("1234567890123", "+42"),
        ] {
            typed.set(Side::Min, text);
            assert_eq!(typed.min, shown, "{text:?}");
        }
        assert_eq!(typed.max, "", "the other bound stays");
    }

    #[test]
    fn steps_follow_how_the_mod_rolls() {
        let stepped = |start: &str, text: &str, side, steps, roll| {
            let mut bounds = Bounds::new(Range::default(), text);
            bounds.set(side, start);
            bounds.step(side, steps, roll);
            bounds.text(side).to_owned()
        };
        let whole = "+42 to maximum Life";
        assert_eq!(stepped("37", whole, Side::Min, 1, None), "38");
        assert_eq!(stepped("1", whole, Side::Min, -3, None), "-2");
        assert_eq!(stepped("6.5", whole, Side::Min, 1, None), "7.5");
        assert_eq!(stepped("", whole, Side::Max, 1, Some(42.0)), "42");
        assert_eq!(stepped("", whole, Side::Min, -1, Some(6.5)), "6");
        assert_eq!(stepped("", whole, Side::Max, -1, Some(6.5)), "7");
        assert_eq!(stepped("", whole, Side::Min, 1, None), "0");
        assert_eq!(stepped("-", whole, Side::Min, 1, Some(42.0)), "-");

        let leech = "Leeches 7.59(7-7.9)% of Physical Damage as Mana";
        assert_eq!(stepped("6.83", leech, Side::Min, 1, None), "6.93");
        assert_eq!(stepped("6.9", leech, Side::Min, 1, None), "7");
        assert_eq!(stepped("1.234", leech, Side::Min, 1, None), "1.334");
        assert_eq!(stepped("", leech, Side::Max, 1, Some(7.59)), "7.6");
    }

    #[test]
    fn only_the_text_at_fault_is_marked() {
        let faults = |min, max| {
            let bounds = bounds(min, max);
            (bounds.is_unusable(Side::Min), bounds.is_unusable(Side::Max))
        };
        assert_eq!(faults("3", "4"), (false, false));
        assert_eq!(faults("-", "4"), (true, false));
        assert_eq!(faults("5", "4"), (true, true));
    }

    proptest! {
        /// Whatever is typed, the text stays a number in progress and the
        /// range is what it reads as
        #[test]
        fn any_typing_leaves_text_that_reads_as_its_range(
            typed in proptest::collection::vec(("[-+0-9.,%x ]{0,14}", any::<bool>()), 0..8)
        ) {
            let mut bounds = bounds("35", "");
            for (text, min) in typed {
                bounds.set(if min { Side::Min } else { Side::Max }, &text);
            }
            prop_assert!(begins_number(&bounds.min) && begins_number(&bounds.max));
            if let Ok(range) = bounds.range() {
                for (text, bound) in [(&bounds.min, range.min), (&bounds.max, range.max)] {
                    prop_assert_eq!(bound.is_none(), text.is_empty());
                    prop_assert!(bound.is_none_or(f64::is_finite));
                    prop_assert_eq!(bound, text.parse().ok().map(|n: f64| n + 0.0));
                }
                prop_assert!(!matches!(
                    (range.min, range.max),
                    (Some(min), Some(max)) if min > max
                ));
            }
        }

        /// Steps there and back again end where they began, on either side
        /// of zero
        #[test]
        fn steps_undo_each_other(
            digits in -1_000_000_i32..1_000_000, places in 0_i32..5, steps in -50_i32..50, fractional: bool
        ) {
            let start = f64::from(digits) / 10_f64.powi(places);
            let start = decimal(start, usize::try_from(places).unwrap());
            let mut bounds = Bounds { fractional, ..bounds(&start, "") };
            bounds.step(Side::Min, steps, None);
            bounds.step(Side::Min, steps.saturating_neg(), None);
            prop_assert_eq!(bounds.min, start);
        }
    }
}
