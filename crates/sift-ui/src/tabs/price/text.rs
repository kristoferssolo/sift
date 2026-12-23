//! How the price tab words numbers, currencies, prices and failures

use sift_core::price_check::{Estimate, Failure, More, Prices, Results, ShownPrice};
use sift_item::Rarity;
use sift_theme::Rarity as RarityToken;
use sift_widgets::theme::TextClass;

use crate::tabs::price::{bounds::Unusable, card::Card, clock};

/// A bound or amount: whole numbers without decimals, others with at most
/// two
pub(super) fn number(value: f64) -> String {
    decimal(value, 2)
}

/// `value` with at most `places` decimals and none that are needless
pub(in crate::tabs) fn decimal(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    let text = match text.split_once('.') {
        Some(_) => text.trim_end_matches('0').trim_end_matches('.'),
        None => &text,
    };
    if text == "-0" { "0" } else { text }.to_owned()
}

/// The colour of an item name; rarities without a token use body text
pub(in crate::tabs) const fn rarity_class(rarity: Option<&Rarity>) -> TextClass {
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
pub(in crate::tabs) fn estimate(estimate: &Estimate) -> String {
    let price = estimate.price();
    approximate(price.amount, price.currency.as_str())
}

/// An amount of the currency with this name as `≈ 38 Chaos`
fn approximate(amount: f64, currency: &str) -> String {
    let currency = currency.strip_suffix(" Orb").unwrap_or(currency);
    format!("≈ {} {currency}", number(amount))
}

/// The price of an earlier check in the words it was shown with
pub(in crate::tabs) fn shown(price: Option<&ShownPrice>) -> String {
    price.map_or_else(
        || "No price".to_owned(),
        |price| {
            if price.estimated {
                approximate(price.amount, &price.currency)
            } else {
                amount(price.amount, &price.currency)
            }
        },
    )
}

/// A listing's price, such as `32 Chaos`
pub(super) fn price(price: &sift_trade::Price) -> String {
    amount(price.amount, &price.currency)
}

fn amount(amount: f64, id: &str) -> String {
    format!("{} {}", number(amount), currency(id))
}

/// A trade currency id such as `exalted` as a name: `Exalted`
fn currency(id: &str) -> String {
    let id = id.replace('-', " ");
    let mut chars = id.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The line above the listings: what is wrong with the controls, or the
/// count of listings and whether they are out of date
pub(super) fn status(card: &Card) -> Option<(String, TextClass)> {
    if let Some(unusable) = card.unusable() {
        let reason = match unusable {
            Unusable::Incomplete => "Finish the number to search",
            Unusable::Inverted => "Min is above max",
        };
        return Some((reason.to_owned(), TextClass::Warning));
    }
    let count = count(&card.prices)?;
    let listed = matches!(card.prices, Prices::Listed(_));
    Some(if listed && card.is_stale() {
        (format!("{count} · Out of date"), TextClass::Warning)
    } else {
        (count, TextClass::Body)
    })
}

/// The listing count, or that the search is running
fn count(prices: &Prices) -> Option<String> {
    match prices {
        Prices::Loading => Some("Searching…".to_owned()),
        Prices::Listed(results) => Some(total(results.total, results.inexact)),
        Prices::Failed(_) | Prices::Unsearched => None,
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
pub(super) fn notice(card: &Card, now: u64) -> Option<(String, TextClass)> {
    match &card.prices {
        Prices::Failed(failure) => Some((failure_text(*failure, now), TextClass::Warning)),
        Prices::Listed(Results { total: 0, .. }) if card.is_stale() => Some((
            "Search to use the changed filters.".to_owned(),
            TextClass::Dim,
        )),
        Prices::Listed(Results { total: 0, .. }) => Some((
            "No matches. Try a wider range or uncheck a filter.".to_owned(),
            TextClass::Dim,
        )),
        Prices::Unsearched => Some(("Search for current prices.".to_owned(), TextClass::Dim)),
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
        Failure::LeagueEnded => "This league has ended",
    };
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use sift_core::settings::Currency;
    use sift_pricing::Price;

    use super::*;

    #[test]
    fn numbers_drop_needless_decimals() {
        assert_eq!(number(128.0), "128");
        assert_eq!(number(6.83), "6.83");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(-0.001), "0");
        assert_eq!(number(2.999), "3");
        assert_eq!(decimal(100.0, 0), "100");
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
                base: Price::new(amount, currency),
                divine: None,
                currency: Currency::default(),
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
