//! How the price tab words numbers, currencies, prices and failures

use sift_core::price_check::{Estimate, Failure, More, Prices, Results};
use sift_item::Rarity;
use sift_theme::Rarity as RarityToken;
use sift_widgets::theme::TextClass;

use crate::tabs::price::clock;

/// A bound or amount: whole numbers without decimals, others with at most
/// two
pub(super) fn number(value: f64) -> String {
    let mut text = format!("{value:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".to_owned() } else { text }
}

/// The colour of an item name; rarities without a token use body text
pub(super) const fn rarity_class(rarity: Option<&Rarity>) -> TextClass {
    TextClass::Rarity(match rarity {
        Some(Rarity::Normal) => RarityToken::Normal,
        Some(Rarity::Magic) => RarityToken::Magic,
        Some(Rarity::Rare) => RarityToken::Rare,
        Some(Rarity::Unique) => RarityToken::Unique,
        Some(Rarity::Gem) => RarityToken::Gem,
        Some(Rarity::Currency) => RarityToken::Currency,
        Some(Rarity::DivinationCard | Rarity::Quest | Rarity::Other(_)) | None => {
            return TextClass::Body;
        }
    })
}

/// The estimate as `≈ 38 Chaos`
pub(super) fn estimate(estimate: &Estimate) -> String {
    let price = &estimate.price;
    let currency = price.currency.as_str();
    let currency = currency.strip_suffix(" Orb").unwrap_or(currency);
    format!("≈ {} {currency}", number(price.amount))
}

/// A listing's price, such as `32 Chaos`
pub(super) fn price(price: &sift_trade::Price) -> String {
    format!("{} {}", number(price.amount), currency(&price.currency))
}

/// A trade currency id such as `exalted` as a name: `Exalted`
fn currency(id: &str) -> String {
    let id = id.replace('-', " ");
    let mut chars = id.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The listing count, or that the search is running; a failed check has none
pub(super) fn count(prices: &Prices) -> Option<String> {
    match prices {
        Prices::Loading => Some("Searching…".to_owned()),
        Prices::Listed(results) => Some(total(results.total, results.inexact)),
        Prices::Failed(_) => None,
    }
}

fn total(total: u64, inexact: bool) -> String {
    let plus = if inexact { "+" } else { "" };
    let noun = if total == 1 && !inexact {
        "listing"
    } else {
        "listings"
    };
    format!("{total}{plus} {noun}")
}

/// What stands in the listings' place when there are none to come
pub(super) fn notice(prices: &Prices, now: u64) -> Option<(String, TextClass)> {
    match prices {
        Prices::Failed(failure) => Some((failure_text(*failure, now), TextClass::Warning)),
        Prices::Listed(Results { total: 0, .. }) => Some((
            "No matches. Try a wider range or uncheck a filter.".to_owned(),
            TextClass::Dim,
        )),
        Prices::Listed(_) | Prices::Loading => None,
    }
}

/// The row below the fetched listings; `None` once all are there
pub(super) fn more(more: More, now: u64) -> Option<(String, TextClass)> {
    match more {
        More::None => None,
        More::Available => Some(("Load more".to_owned(), TextClass::Dim)),
        More::Loading => Some(("Loading…".to_owned(), TextClass::Dim)),
        More::Failed(failure) => Some((failure_text(failure, now), TextClass::Warning)),
    }
}

fn failure_text(failure: Failure, now: u64) -> String {
    let text = match failure {
        Failure::RateLimited { until } => {
            return clock::wait(until, now).map_or_else(
                || "Rate limit over, try again".to_owned(),
                |wait| format!("Rate limited, retry in {wait}"),
            );
        }
        Failure::Challenged => "Open the trade site in a browser",
        Failure::Busy => "Trade busy, try again",
        Failure::Unreachable => "Trade site unreachable",
        Failure::Rejected => "Search refused",
    };
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use sift_pricing::Price;

    use super::*;

    #[test]
    fn numbers_drop_needless_decimals() {
        assert_eq!(number(128.0), "128");
        assert_eq!(number(6.83), "6.83");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(-0.001), "0");
        assert_eq!(number(2.999), "3");
    }

    #[test]
    fn currencies_read_as_names() {
        assert_eq!(currency("exalted"), "Exalted");
        assert_eq!(currency("chaos"), "Chaos");
        assert_eq!(currency("architects-orb"), "Architects orb");
    }

    #[test]
    fn listing_counts_name_their_number() {
        assert_eq!(total(0, false), "0 listings");
        assert_eq!(total(1, false), "1 listing");
        assert_eq!(total(18, false), "18 listings");
        assert_eq!(total(10_000, true), "10000+ listings");
    }

    #[test]
    fn estimates_are_marked_as_approximate() {
        let of = |amount, currency: &str| {
            estimate(&Estimate {
                price: Price::new(amount, currency),
                credit: "",
            })
        };
        assert_eq!(of(38.0, "Chaos Orb"), "≈ 38 Chaos");
        assert_eq!(of(3.456, "Divine Orb"), "≈ 3.46 Divine");
    }

    #[test]
    fn a_rate_limit_counts_down_and_then_invites_a_retry() {
        let failed = |now| failure_text(Failure::RateLimited { until: 100 }, now);
        assert_eq!(failed(40), "Rate limited, retry in 60 s");
        assert_eq!(failed(99), "Rate limited, retry in 1 s");
        assert_eq!(failed(100), "Rate limit over, try again");
    }
}
