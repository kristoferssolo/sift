//! What a fetcher needs to know about one remote resource
//!
//! A [`Feed`] describes a single GET request: where it goes, how long its
//! response stays useful and how to parse it. It never performs IO; the
//! orchestration in `sift-core` sends the request, caches the body and
//! applies rate limits.
use std::time::Duration;

use crate::error::ParseError;

/// One cacheable GET resource
pub trait Feed {
    type Output;

    /// Who provides the data, for credit and diagnostics
    fn source(&self) -> Source;
    /// The host the request goes to, which selects its rate limiter
    fn host(&self) -> Host;
    /// Rate-limiter endpoint name
    fn endpoint(&self) -> &'static str;
    fn url(&self) -> String;
    /// Key of the response in the cache, unique per game, league and resource
    fn cache_key(&self) -> String;
    fn policy(&self) -> CachePolicy;

    /// Parse a response body
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] when the body does not have the documented
    /// shape.
    fn parse(&self, body: &[u8]) -> Result<Self::Output, ParseError>;

    /// Whether a parsed response may be cached
    ///
    /// A response that only says the data is not ready yet is used once and
    /// never stored.
    fn is_cacheable(&self, _output: &Self::Output) -> bool {
        true
    }

    /// When to ask again after an uncacheable response fetched at `now`
    fn retry_at(&self, _output: &Self::Output, now: u64) -> u64 {
        now.saturating_add(self.policy().retry.as_secs())
    }
}

/// How long a cached response stays useful
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CachePolicy {
    /// Served without contacting the source
    pub fresh: Duration,
    /// After `fresh`, served while a refresh runs, and served when a refresh
    /// fails; dropped after `fresh + stale`
    pub stale: Duration,
    /// After a failed or uncacheable fetch, the next attempt waits this long
    pub retry: Duration,
}

impl CachePolicy {
    /// How long the cache keeps the response
    #[must_use]
    pub const fn lifetime(&self) -> Duration {
        self.fresh.saturating_add(self.stale)
    }
}

/// The hosts pricing data comes from; each gets its own rate limiter
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Host {
    /// `www.pathofexile.com`, shared with the trade API
    PathOfExile,
    /// `web.poecdn.com`, GGG's CDN for public API data
    PoeCdn,
    /// `poe.ninja`
    PoeNinja,
}

/// The provider of a piece of data
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Source {
    /// GGG's public Currency Exchange digest
    CurrencyExchange,
    /// GGG's league list
    Leagues,
    /// poe.ninja economy overviews
    PoeNinja,
}

/// Visible credit for a source, linking to it
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Credit {
    pub text: &'static str,
    pub url: &'static str,
}

impl Source {
    /// The credit the UI shows next to data from this source
    #[must_use]
    pub const fn credit(self) -> Credit {
        match self {
            Self::CurrencyExchange => Credit {
                text: "Currency Exchange data by Grinding Gear Games",
                url: "https://www.pathofexile.com/developer/docs/reference#currency-exchange",
            },
            Self::Leagues => Credit {
                text: "League data by Grinding Gear Games",
                url: "https://www.pathofexile.com/trade",
            },
            Self::PoeNinja => Credit {
                text: "Prices by poe.ninja",
                url: "https://poe.ninja",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poe_ninja_is_credited_by_name() {
        let credit = Source::PoeNinja.credit();
        assert_eq!(credit.text, "Prices by poe.ninja");
        assert_eq!(credit.url, "https://poe.ninja");
    }
}
