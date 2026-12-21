//! Stat filters: merging equal trade stats, bounds around rolls, and the
//! influence pseudo stats

use sift_item::{Influence, ModSource, Roll};
use sift_stats::ItemStat;

use crate::query::{Range, StatFilter};

/// How far a stat filter reaches from the item's roll, as a fraction of the
/// roll's magnitude
///
/// The default searches for rolls at least 90% as good as the item's and
/// leaves the upper bound open, so better items still show up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// Fraction below the roll the minimum sits at; negative or non-finite
    /// values count as zero
    pub below: f64,
    /// Fraction above the roll for a maximum, or no maximum
    pub above: Option<f64>,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self {
            below: 0.1,
            above: None,
        }
    }
}

/// Trade pseudo stats of the `PoE1` influences that have one; the eldritch
/// influences show through their implicit stats instead
const INFLUENCE_STATS: [(Influence, &str, &str); 6] = [
    (
        Influence::Shaper,
        "pseudo.pseudo_has_shaper_influence",
        "Has Shaper Influence",
    ),
    (
        Influence::Elder,
        "pseudo.pseudo_has_elder_influence",
        "Has Elder Influence",
    ),
    (
        Influence::Crusader,
        "pseudo.pseudo_has_crusader_influence",
        "Has Crusader Influence",
    ),
    (
        Influence::Redeemer,
        "pseudo.pseudo_has_redeemer_influence",
        "Has Redeemer Influence",
    ),
    (
        Influence::Hunter,
        "pseudo.pseudo_has_hunter_influence",
        "Has Hunter Influence",
    ),
    (
        Influence::Warlord,
        "pseudo.pseudo_has_warlord_influence",
        "Has Warlord Influence",
    ),
];

/// The lines of one trade stat, which may span several modifiers
pub(super) struct Matched<'a> {
    trade_id: &'a str,
    source: ModSource,
    text: String,
    /// Sum of each line's value; the trade site adds up equal stats
    value: Option<f64>,
    integral: bool,
}

impl<'a> Matched<'a> {
    pub(super) fn add(
        stats: &mut Vec<Self>,
        trade_id: &'a str,
        stat: &ItemStat<'_>,
        rolls: &[Roll],
    ) {
        let finite: Vec<f64> = rolls
            .iter()
            .map(|roll| roll.value)
            .filter(|value| value.is_finite())
            .collect();
        let value = mean(&finite);
        let integral = finite.iter().all(|value| value.fract() == 0.0);
        if let Some(known) = stats.iter_mut().find(|known| known.trade_id == trade_id) {
            known.text.push('\n');
            known.text.push_str(&stat.text);
            known.value = match (known.value, value) {
                (Some(a), Some(b)) => Some(a + b).filter(|sum| sum.is_finite()),
                (a, b) => a.or(b),
            };
            known.integral &= integral;
            return;
        }
        stats.push(Self {
            trade_id,
            source: stat.source,
            text: stat.text.clone(),
            value,
            integral,
        });
    }

    /// The filter for this stat; `priced_by_stats` is false for items
    /// priced by name or tier, whose stats start off
    pub(super) fn filter(self, priced_by_stats: bool, tolerance: Tolerance) -> StatFilter {
        let range = self.value.map_or_else(Range::default, |value| {
            around(value, self.integral, tolerance)
        });
        // Crafted, enchanted and socketed stats can be changed by the buyer
        let enabled = priced_by_stats
            && !matches!(
                self.source,
                ModSource::Crafted | ModSource::Enchant | ModSource::Rune | ModSource::Unknown
            );
        StatFilter {
            trade_id: self.trade_id.to_owned(),
            text: self.text,
            source: self.source,
            value: self.value,
            range,
            enabled,
        }
    }
}

pub(super) fn influence_filter(influence: Influence) -> Option<StatFilter> {
    let (_, id, text) = INFLUENCE_STATS
        .iter()
        .find(|(known, _, _)| *known == influence)?;
    Some(StatFilter {
        trade_id: (*id).to_owned(),
        text: (*text).to_owned(),
        source: ModSource::Explicit,
        value: None,
        range: Range::default(),
        enabled: true,
    })
}

/// Mean of finite values; `None` when there are none or the sum overflows
fn mean(values: &[f64]) -> Option<f64> {
    let count = u32::try_from(values.len()).ok().filter(|n| *n > 0)?;
    let mean = values.iter().sum::<f64>() / f64::from(count);
    mean.is_finite().then_some(mean)
}

/// Bounds around `value`, rounded outwards: whole numbers for whole rolls,
/// hundredths otherwise
fn around(value: f64, integral: bool, tolerance: Tolerance) -> Range {
    let fraction = |f: f64| if f.is_finite() { f.max(0.0) } else { 0.0 };
    let reach = |f: f64| value.abs() * fraction(f);
    let round = |bound: f64, down: bool| {
        let scale = if integral { 1.0 } else { 100.0 };
        let scaled = bound * scale;
        let rounded = if down { scaled.floor() } else { scaled.ceil() };
        Some(rounded / scale).filter(|bound| bound.is_finite())
    };
    Range {
        min: round(value - reach(tolerance.below), true),
        max: tolerance
            .above
            .and_then(|above| round(value + reach(above), false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_round_outwards() {
        let tolerance = Tolerance {
            below: 0.1,
            above: Some(0.1),
        };
        assert_eq!(
            around(42.0, true, tolerance),
            Range {
                min: Some(37.0),
                max: Some(47.0)
            }
        );
        assert_eq!(
            around(7.59, false, tolerance),
            Range {
                min: Some(6.83),
                max: Some(8.35)
            }
        );
        // Negative rolls widen towards more negative values
        assert_eq!(around(-12.0, true, Tolerance::default()).min, Some(-14.0));
    }

    #[test]
    fn bad_tolerances_count_as_zero() {
        let tolerance = Tolerance {
            below: f64::NAN,
            above: Some(-1.0),
        };
        assert_eq!(around(10.0, true, tolerance), Range::exactly(10.0));
    }

    #[test]
    fn means_ignore_nothing_but_need_values() {
        assert_eq!(mean(&[]), None);
        assert_eq!(mean(&[5.0, 82.0]), Some(43.5));
        assert_eq!(mean(&[f64::MAX, f64::MAX]), None);
    }
}
