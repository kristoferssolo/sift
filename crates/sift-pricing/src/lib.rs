//! Economy models, price sources and currency conversion
//!
//! This crate is pure and synchronous. It describes each remote resource as
//! a [`Feed`] (URL, cache key, cache policy and parser) and models what the
//! responses mean: [`PriceBook`]s of item prices, [`Rates`] between
//! currencies and the [`League`]s of each game. `sift-core` performs the
//! requests, caches the bodies in `cache.db` and applies rate limits.
//!
//! Sources, per [ADR 0008](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0008-trade-and-external-services.md):
//!
//! - [`ExchangeFeed`]: GGG's public Currency Exchange digest, the primary
//!   source of currency rates
//! - [`NinjaFeed`]: poe.ninja economy overviews, the source of item prices
//!   and the fallback for currency rates; every display of its data credits
//!   poe.ninja through [`Source::credit`]
//! - [`LeaguesFeed`]: the trade site's league list
//!
//! Every feed takes an explicit [`Game`] and, where data is
//! per league, a [`LeagueId`](sift_game::LeagueId).
//!
//! ```
//! use sift_pricing::{CHAOS_ORB, DIVINE_ORB, Price, Rates};
//!
//! let mut rates = Rates::new(CHAOS_ORB);
//! rates.insert(DIVINE_ORB, 235.0);
//! let price = rates.convert(&Price::new(470.0, CHAOS_ORB), DIVINE_ORB);
//! assert_eq!(price, Some(Price::new(2.0, DIVINE_ORB)));
//! ```

mod book;
mod currency;
mod error;
mod exchange;
mod feed;
mod league;
mod ninja;

use std::fmt::Write;

use sift_game::Game;

pub use crate::{
    book::{PriceBook, PriceLine},
    currency::{CHAOS_ORB, CurrencyName, DIVINE_ORB, EXALTED_ORB, Price, Rates},
    error::ParseError,
    exchange::{Digest, ExchangeFeed, HOUR, ItemNames, Market},
    feed::{CachePolicy, Credit, Feed, Host, Source},
    league::{
        League, LeagueChoice, LeagueKind, LeagueSelection, LeaguesFeed, Lifespan, Resolved,
        Rollover, Rules, parse_leagues, resolve,
    },
    ninja::{ExchangeCategory, NinjaFeed},
};

/// Whether `value` can be a price or a rate
fn is_valid(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Percent-encode `value` for a URL query or path segment
///
/// Everything but RFC 3986 unreserved characters is encoded, so league names
/// with spaces, apostrophes or `&` stay one value.
fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            // Writing to a String cannot fail
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// The short game name used in cache keys and URLs
const fn game_key(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_are_percent_encoded() {
        assert_eq!(
            encode_component("Conquerors of Wraeclast"),
            "Conquerors%20of%20Wraeclast"
        );
        assert_eq!(encode_component("A&B=c/d'é"), "A%26B%3Dc%2Fd%27%C3%A9");
        assert_eq!(encode_component("Std-1.2_x~"), "Std-1.2_x~");
    }
}
