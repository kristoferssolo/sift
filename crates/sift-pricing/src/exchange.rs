//! GGG's public Currency Exchange digest
//!
//! `GET https://web.poecdn.com/api/currency-exchange[/<realm>][/<id>]`
//! returns, for one hour, every market (a pair of currencies) that traded in
//! any league: the volume of each side and the lowest and highest ratios and
//! stocks. Markets name currencies by base item id, such as
//! `Metadata/Items/Currency/CurrencyRerollRare`. The `id` is the hour's Unix
//! timestamp; a response whose `next_change_id` equals the requested `id`
//! marks the end of the stream, so the current hour is never available and
//! the newest complete hour is the one before it. The endpoint has been
//! public since 3.29 and needs no OAuth client.
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use serde::Deserialize;
use sift_data::Tables;
use sift_game::{Game, LeagueId};

use crate::{
    currency::{CurrencyName, Rates},
    error::ParseError,
    feed::{CachePolicy, Feed, Host, Source},
    game_key, is_valid,
};

const BASE_URL: &str = "https://web.poecdn.com/api/currency-exchange";
/// Seconds in an hour, the digest's granularity
pub const HOUR: u64 = 3600;

/// A complete hour never changes, so it stays fresh until a newer hour
/// replaces it. A failed request is retried after five minutes; a
/// not-yet-published hour only at the next hour boundary, as GGG asks
const POLICY: CachePolicy = CachePolicy {
    fresh: Duration::from_hours(3),
    stale: Duration::from_hours(21),
    retry: Duration::from_mins(5),
};

/// The digest of one game's PC realm for one hour
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct ExchangeFeed {
    game: Game,
    hour: u64,
}

impl ExchangeFeed {
    /// The digest of the hour containing `unix_seconds`
    #[must_use]
    pub const fn new(game: Game, unix_seconds: u64) -> Self {
        Self {
            game,
            hour: unix_seconds.saturating_sub(unix_seconds.rem_euclid(HOUR)),
        }
    }

    /// The newest complete hour at `now_unix`: the one before the current
    /// hour
    #[must_use]
    pub const fn latest(game: Game, now_unix: u64) -> Self {
        Self::new(game, now_unix.saturating_sub(HOUR))
    }

    /// The hour before this one
    #[must_use]
    pub const fn previous(self) -> Option<Self> {
        match self.hour.checked_sub(HOUR) {
            Some(hour) => Some(Self {
                game: self.game,
                hour,
            }),
            None => None,
        }
    }

    #[must_use]
    pub const fn game(self) -> Game {
        self.game
    }

    /// Unix timestamp of the hour's start
    #[must_use]
    pub const fn hour(self) -> u64 {
        self.hour
    }
}

impl Feed for ExchangeFeed {
    type Output = Digest;

    fn source(&self) -> Source {
        Source::CurrencyExchange
    }

    fn host(&self) -> Host {
        Host::PoeCdn
    }

    fn endpoint(&self) -> &'static str {
        "currency-exchange"
    }

    fn url(&self) -> String {
        match self.game {
            Game::Poe1 => format!("{BASE_URL}/{}", self.hour),
            Game::Poe2 => format!("{BASE_URL}/poe2/{}", self.hour),
        }
    }

    fn cache_key(&self) -> String {
        format!("exchange:{}:{}", game_key(self.game), self.hour)
    }

    fn policy(&self) -> CachePolicy {
        POLICY
    }

    fn parse(&self, body: &[u8]) -> Result<Digest, ParseError> {
        Digest::parse(body)
    }

    fn is_cacheable(&self, digest: &Digest) -> bool {
        digest.covers(self.hour)
    }

    /// The end of the stream: GGG asks callers to wait for the next hourly
    /// boundary
    fn retry_at(&self, _digest: &Digest, now: u64) -> u64 {
        now.saturating_sub(now.rem_euclid(HOUR))
            .saturating_add(HOUR)
    }
}

/// One hour of Currency Exchange history
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Digest {
    pub next_change_id: u64,
    #[serde(default)]
    pub markets: Vec<Market>,
}

/// One currency pair's trades in one league during the hour
///
/// Each map is keyed by the base item ids of the pair.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Market {
    pub league: String,
    pub market_id: String,
    #[serde(default)]
    pub market_pair: Vec<String>,
    #[serde(default)]
    pub volume_traded: HashMap<String, f64>,
    #[serde(default)]
    pub lowest_stock: HashMap<String, f64>,
    #[serde(default)]
    pub highest_stock: HashMap<String, f64>,
    #[serde(default)]
    pub lowest_ratio: HashMap<String, f64>,
    #[serde(default)]
    pub highest_ratio: HashMap<String, f64>,
}

impl Digest {
    /// Parse a digest response
    ///
    /// # Errors
    ///
    /// Returns [`ParseError::Json`] when the body is not a digest.
    pub fn parse(body: &[u8]) -> Result<Self, ParseError> {
        Ok(serde_json::from_slice(body)?)
    }

    /// Whether this response is the digest of `hour`, rather than the end of
    /// the stream before `hour` was published
    #[must_use]
    pub const fn covers(&self, hour: u64) -> bool {
        self.next_change_id > hour
    }

    /// Currency values in `base` for one league
    ///
    /// Starting from the base, each step values the currencies that trade
    /// directly with an already valued one, through the market that moved
    /// the most base value. Currencies without a name in `names` are left
    /// out. Returns `None` when `names` does not know `base`.
    #[must_use]
    pub fn rates(
        &self,
        league: &LeagueId,
        base: &CurrencyName,
        names: &ItemNames,
    ) -> Option<Rates> {
        let base_id = names.id(base.as_str())?;
        let markets: Vec<(&str, &str, f64, &Market)> = self
            .markets
            .iter()
            .filter(|market| market.league == league.0)
            .filter_map(|market| {
                let (a, b) = market.pair()?;
                Some((a, b, market.rate()?, market))
            })
            .collect();

        let mut values: HashMap<&str, f64> = HashMap::from([(base_id, 1.0)]);
        loop {
            // BTreeMap keeps ties deterministic
            let mut found: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
            for &(a, b, rate, market) in &markets {
                // One a buys `rate` b, so one b is worth 1/rate a
                for (known, unknown, unknown_in_known) in [(a, b, rate.recip()), (b, a, rate)] {
                    let Some(&known_value) = values.get(known) else {
                        continue;
                    };
                    if values.contains_key(unknown) {
                        continue;
                    }
                    let value = known_value * unknown_in_known;
                    let weight =
                        known_value * market.volume_traded.get(known).copied().unwrap_or_default();
                    let better = found.get(unknown).is_none_or(|(_, best)| weight > *best);
                    if is_valid(value) && better {
                        found.insert(unknown, (value, weight));
                    }
                }
            }
            if found.is_empty() {
                break;
            }
            values.extend(found.into_iter().map(|(id, (value, _))| (id, value)));
        }

        let mut rates = Rates::new(base.clone());
        for (id, value) in values {
            if let Some(name) = names.name(id) {
                rates.insert(name, value);
            }
        }
        Some(rates)
    }
}

impl Market {
    /// The two base item ids, from `market_pair` or else `market_id`
    #[must_use]
    pub fn pair(&self) -> Option<(&str, &str)> {
        match self.market_pair.as_slice() {
            [a, b] => Some((a.as_str(), b.as_str())),
            _ => self.market_id.split_once('|'),
        }
    }

    /// Units of the second currency one of the first bought during the hour
    ///
    /// The traded volumes give the volume-weighted average. A market with no
    /// volume on either side falls back to the geometric mean of the lowest
    /// and highest ratios.
    #[must_use]
    pub fn rate(&self) -> Option<f64> {
        let (a, b) = self.pair()?;
        let ratio = |map: &HashMap<String, f64>| {
            let rate = map.get(b)? / map.get(a)?;
            is_valid(rate).then_some(rate)
        };
        ratio(&self.volume_traded).or_else(|| {
            let mean = (ratio(&self.lowest_ratio)? * ratio(&self.highest_ratio)?).sqrt();
            is_valid(mean).then_some(mean)
        })
    }
}

/// Base item ids and English names, both ways
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ItemNames {
    by_id: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

impl ItemNames {
    /// Index the base items of a game data bundle
    #[must_use]
    pub fn from_tables(tables: &Tables) -> Self {
        tables
            .bases
            .iter()
            .filter_map(|base| Some((tables.text(base.id)?, tables.text(base.name)?)))
            .collect()
    }

    #[must_use]
    pub fn name(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(String::as_str)
    }

    /// The base item id of a name; with several, the first one indexed
    #[must_use]
    pub fn id(&self, name: &str) -> Option<&str> {
        self.by_name.get(name).map(String::as_str)
    }
}

impl<I: Into<String>, N: Into<String>> FromIterator<(I, N)> for ItemNames {
    fn from_iter<T: IntoIterator<Item = (I, N)>>(pairs: T) -> Self {
        let mut names = Self::default();
        for (id, name) in pairs {
            let (id, name) = (id.into(), name.into());
            names
                .by_name
                .entry(name.clone())
                .or_insert_with(|| id.clone());
            names.by_id.insert(id, name);
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_truncate_and_the_latest_is_the_previous_complete_hour() {
        let feed = ExchangeFeed::latest(Game::Poe1, 1_797_870_000);
        assert_eq!(feed.hour(), 1_797_865_200);
        assert_eq!(
            feed.url(),
            "https://web.poecdn.com/api/currency-exchange/1797865200"
        );
        assert_eq!(feed.cache_key(), "exchange:poe1:1797865200");
        assert_eq!(feed.previous().map(ExchangeFeed::hour), Some(1_797_861_600));
        let poe2 = ExchangeFeed::new(Game::Poe2, 1_797_865_201);
        assert_eq!(
            poe2.url(),
            "https://web.poecdn.com/api/currency-exchange/poe2/1797865200"
        );
        assert_eq!(ExchangeFeed::new(Game::Poe1, 5).previous(), None);
        // An unpublished hour is asked for again at the next boundary
        let end = Digest {
            next_change_id: feed.hour(),
            markets: Vec::new(),
        };
        assert_eq!(feed.retry_at(&end, 1_797_870_000), 1_797_872_400);
    }

    #[test]
    fn the_pair_falls_back_to_the_market_id() {
        let market = Market {
            league: "Covens".to_owned(),
            market_id: "A|B".to_owned(),
            market_pair: Vec::new(),
            volume_traded: HashMap::from([("A".to_owned(), 2.0), ("B".to_owned(), 10.0)]),
            lowest_stock: HashMap::new(),
            highest_stock: HashMap::new(),
            lowest_ratio: HashMap::new(),
            highest_ratio: HashMap::new(),
        };
        assert_eq!(market.pair(), Some(("A", "B")));
        assert_eq!(market.rate(), Some(5.0));
    }

    #[test]
    fn names_resolve_both_ways_and_keep_the_first_id() {
        let names: ItemNames = [("Metadata/A", "Orb"), ("Metadata/B", "Orb")]
            .into_iter()
            .collect();
        assert_eq!(names.name("Metadata/B"), Some("Orb"));
        assert_eq!(names.id("Orb"), Some("Metadata/A"));
        assert_eq!(names.id("Shard"), None);
    }
}
