//! How the economy tab words prices, limits, categories and notices

use std::iter;

use sift_core::{
    audit::{Category, Change, GameAudit, Hides, Notice, Status, TierLimit},
    settings::Currency,
};
use sift_game::Game;

use crate::tabs::price::text::decimal;

/// The currencies prices show in
#[derive(Clone, Copy, Debug)]
pub(super) struct Units {
    /// The short name of the game's currency
    base: &'static str,
    /// What a divine orb costs in it; `None` to show no divine orbs
    divine: Option<f64>,
}

impl Units {
    /// The currencies the user wants for the prices of `audit`
    pub(super) fn new(game: Game, audit: &GameAudit) -> Self {
        let divine = match (&audit.status, audit.currency) {
            (Status::Ready(list), Currency::Divine) => list.divine,
            _ => None,
        };
        let base = match game {
            Game::Poe1 => "Chaos",
            Game::Poe2 => "Exalted",
        };
        Self { base, divine }
    }

    /// The digits and the currency of `value`: divine orbs from one of them
    /// on, as in a price check
    fn split(self, value: f64) -> (String, &'static str) {
        match self.divine {
            Some(divine) if value >= divine => (amount(value / divine), "Divine"),
            _ => (amount(value), self.base),
        }
    }

    /// The price of the item that `change` moves
    pub(super) fn price(self, change: &Change) -> String {
        let units = Self {
            divine: self.divine.filter(|_| !change.is_divine_orb()),
            ..self
        };
        let (amount, unit) = units.split(change.price);
        format!("{amount} {unit}")
    }
}

/// `value` with two to four digits, which is all that a glance takes in
pub(super) fn amount(value: f64) -> String {
    match value {
        10_000_000.0.. => format!("{}m", decimal(value / 1e6, 0)),
        10_000.0.. => format!("{}k", decimal(value / 1e3, 0)),
        100.0.. => decimal(value, 0),
        10.0.. => decimal(value, 1),
        0.1.. => decimal(value, 2),
        0.01.. => decimal(value, 3),
        _ => decimal(value, 4),
    }
}

/// The prices each of `tiers` is for, such as `T2 · 10 to under 100`
///
/// The first one names the currency, and with a second currency every one
/// does.
pub(super) fn limits(tiers: &[TierLimit], units: Units) -> Vec<String> {
    let limits: Vec<_> = tiers
        .iter()
        .map(|tier| tier.from.map(|from| units.split(from)))
        .collect();
    let mut used = limits.iter().flatten().map(|(_, unit)| unit);
    let first = used.next();
    let mixed = used.any(|unit| Some(unit) != first);
    let named = |(amount, unit): &(String, &str)| {
        if mixed {
            format!("{amount} {unit}")
        } else {
            amount.clone()
        }
    };
    let above = iter::once(None).chain(limits.iter().map(Option::as_ref));
    let ranges = tiers.iter().zip(&limits).zip(above);
    let ranges = ranges.map(|((tier, from), above)| {
        let name = &tier.name;
        match (from, above) {
            (Some((from, unit)), None) => format!("{name} · {from}+ {unit}"),
            // One currency for both ends is named once
            (Some((from, unit)), Some(above)) if *unit == above.1 => {
                format!("{name} · {from} to under {}", named(above))
            }
            (Some(from), Some(above)) => {
                format!("{name} · {} to under {}", named(from), named(above))
            }
            (None, Some(above)) => format!("{name} · Below {}", named(above)),
            (None, None) => format!("{name} · Any price"),
        }
    });
    ranges.collect()
}

/// A `$type` such as `currency->oil` as the picker names it, with the number
/// of its changes
pub(super) fn category(category: &Category) -> String {
    let mut letters = category.kind.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    let name: String = first.into_iter().chain(letters).collect();
    let name = name.replace("->", " · ");
    match category.changes.len() {
        0 => name,
        changes => format!("{name} ({changes})"),
    }
}

/// `count` of `thing`, in the plural unless it is one
fn count(count: usize, thing: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {thing}{plural}")
}

pub(super) fn apply(changes: usize) -> String {
    format!("Apply {} to filter", count(changes, "change"))
}

/// What a move hides, next to the item's name
pub(super) const fn hides(hides: Hides) -> Option<&'static str> {
    match hides {
        Hides::Nothing => None,
        Hides::SingleDrops => Some("Hides single drops"),
        Hides::Everything => Some("Hides it"),
    }
}

/// What the last request did to the filter in `file`
pub(super) fn notice(audit: &GameAudit, file: &str) -> Option<String> {
    if audit.busy {
        return Some("Comparing…".to_owned());
    }
    Some(match audit.notice? {
        Notice::Applied(moved) => format!("{} applied to {file}", count(moved, "change")),
        Notice::Restored(moved) => format!("Restored {}", count(moved, "tier")),
        Notice::Outdated => "Not applied: the filter or prices changed".to_owned(),
    })
}

/// Why `shown` has no changes, when the audit offers `all`
pub(super) fn nothing(shown: Option<&Category>, all: &[Category]) -> &'static str {
    match shown {
        None => "No tiers with known prices in this filter.",
        Some(shown) if shown.too_new => "Not enough price history yet.",
        Some(_) if all.iter().any(|category| !category.changes.is_empty()) => {
            "All tiers match current prices. Choose another category."
        }
        Some(_) => "All tiers match current prices.",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sift_core::audit::{Audit, Direction};
    use sift_filter::Document;
    use sift_pricing::Source;

    use super::*;

    fn tier(name: &str, from: Option<f64>) -> TierLimit {
        TierLimit {
            name: name.to_owned(),
            from,
        }
    }

    #[test]
    fn amounts_keep_their_first_digits() {
        for (value, text) in [
            (240_000.0, "240k"),
            (12_345_678.0, "12m"),
            (9_999.0, "9999"),
            (130.77, "131"),
            (49.19, "49.2"),
            (30.0, "30"),
            (2.5, "2.5"),
            (0.219, "0.22"),
            (0.0848, "0.085"),
            (0.03, "0.03"),
            (0.0061, "0.0061"),
        ] {
            assert_eq!(amount(value), text);
        }
    }

    #[test]
    fn limits_read_from_the_most_valuable_tier_down() {
        let tiers = [
            tier("S", Some(100.0)),
            tier("A", Some(10.0)),
            tier("B", None),
        ];
        let expected = ["S · 100+ Exalted", "A · 10 to under 100", "B · Below 10"];
        let units = |base, divine| Units { base, divine };
        let base = units("Exalted", None);
        assert_eq!(limits(&tiers, base), expected);
        assert_eq!(limits(&tiers[..1], base), ["S · 100+ Exalted"]);
        assert_eq!(limits(&tiers[2..], base), ["B · Any price"]);
        assert_eq!(limits(&[], base), [""; 0]);

        // Too cheap for divine orbs
        assert_eq!(limits(&tiers, units("Exalted", Some(500.0))), expected);
        let mixed = [
            "S · 2+ Divine",
            "A · 10 Chaos to under 2 Divine",
            "B · Below 10 Chaos",
        ];
        assert_eq!(limits(&tiers, units("Chaos", Some(50.0))), mixed);
        let five = [tiers[0].clone(), tiers[1].clone(), tier("B", Some(2.0))];
        let last = limits(&five, units("Chaos", Some(50.0))).pop();
        assert_eq!(last.as_deref(), Some("B · 2 to under 10 Chaos"));
        let divine = ["S · 20+ Divine", "A · 2 to under 20", "B · Below 2"];
        assert_eq!(limits(&tiers, units("Chaos", Some(5.0))), divine);
    }

    #[test]
    fn prices_follow_the_currency_the_user_wants() {
        let list = Audit {
            categories: Vec::new(),
            divine: Some(200.0),
            fetched_at: 0,
            credit: Source::PoeNinja.credit(),
        };
        let audit = |currency| GameAudit {
            status: Status::Ready(Arc::new(list.clone())),
            currency,
            ..GameAudit::default()
        };
        let document = Document::parse("Show\n", Game::Poe1);
        let rule = document.blocks().next().unwrap().id();
        let change = |base: &str, price| Change {
            base: base.to_owned(),
            price,
            from: "T2".to_owned(),
            to: "T1".to_owned(),
            direction: Direction::Raise,
            hides: Hides::Nothing,
            route: (rule, rule),
        };
        let divine = Units::new(Game::Poe1, &audit(Currency::Divine));
        assert_eq!(divine.price(&change("Sacred Orb", 300.0)), "1.5 Divine");
        assert_eq!(divine.price(&change("Sacred Orb", 199.0)), "199 Chaos");
        assert_eq!(divine.price(&change("Divine Orb", 200.0)), "200 Chaos");
        let base = Units::new(Game::Poe2, &audit(Currency::Base));
        assert_eq!(base.price(&change("Sacred Orb", 300.0)), "300 Exalted");
    }

    #[test]
    fn categories_show_their_path() {
        let of = |kind: &str| {
            category(&Category {
                kind: kind.to_owned(),
                tiers: Vec::new(),
                changes: Vec::new(),
                too_new: false,
            })
        };
        assert_eq!(of("divination"), "Divination");
        assert_eq!(of("currency->oil"), "Currency · oil");
    }

    #[test]
    fn counts_agree_with_their_noun() {
        assert_eq!(apply(1), "Apply 1 change to filter");
        assert_eq!(apply(7), "Apply 7 changes to filter");
    }
}
