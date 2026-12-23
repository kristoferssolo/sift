//! How the economy tab words prices, limits, categories and notices

use sift_core::audit::{Category, GameAudit, Hides, Notice, TierLimit};
use sift_game::Game;

use crate::tabs::price::text::decimal;

/// The short name of the currency prices are in
pub(super) const fn unit(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "Chaos",
        Game::Poe2 => "Exalted",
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

/// The prices each of `tiers` is for, such as `T2 · 10 to under 100`; the
/// first one names the currency
pub(super) fn limits(tiers: &[TierLimit], game: Game) -> Vec<String> {
    let above = std::iter::once(None).chain(tiers.iter().map(|tier| tier.from));
    let ranges = tiers.iter().zip(above).map(|(tier, above)| {
        let name = &tier.name;
        match (tier.from.map(amount), above.map(amount)) {
            (Some(from), None) => format!("{name} · {from}+ {}", unit(game)),
            (Some(from), Some(above)) => format!("{name} · {from} to under {above}"),
            (None, Some(above)) => format!("{name} · Below {above}"),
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
    use super::*;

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
        let tier = |name: &str, from| TierLimit {
            name: name.to_owned(),
            from,
        };
        let tiers = [
            tier("S", Some(100.0)),
            tier("A", Some(10.0)),
            tier("B", None),
        ];
        let expected = ["S · 100+ Exalted", "A · 10 to under 100", "B · Below 10"];
        assert_eq!(limits(&tiers, Game::Poe2), expected);
        assert_eq!(limits(&tiers[..1], Game::Poe1), ["S · 100+ Chaos"]);
        assert_eq!(limits(&tiers[2..], Game::Poe1), ["B · Any price"]);
        assert_eq!(limits(&[], Game::Poe1), [""; 0]);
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
