//! Pricing service: league discovery, item prices and currency rates
//!
//! Fetches the feeds `sift-pricing` describes through an [`HttpTransport`],
//! caches their bodies in `cache.db` and spaces requests with one rate
//! limiter per host. A stale response is served while one background refresh
//! replaces it; a refresh per cache key runs at a time; failures cool the key
//! down before the next attempt. Every call takes an
//! explicit [`Game`] and, where prices are per league, a [`LeagueId`].
//!
//! [`PricingService::start`] runs a [`Refresher`] on the app's runtime that
//! keeps the watched leagues' feeds fresh on a timer, so reads such as
//! [`PricingService::item_price`] are served from memory.
//!
//! Sources and their freshness:
//!
//! | Data | Source | Fresh | Served stale up to |
//! | --- | --- | --- | --- |
//! | Leagues | trade site `data/leagues` | 1 h | 7 days |
//! | Currency rates | GGG Currency Exchange, newest complete hour | 3 h per hour | 1 day |
//! | Item prices, fallback rates | poe.ninja overviews | 10 min | 1 day |
mod error;
mod fetch;
mod keys;
mod limit;
mod refresh;
mod switch;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use sift_game::{Game, LeagueId};
use sift_net::HttpTransport;
use sift_pricing::{
    CHAOS_ORB, CurrencyName, EXALTED_ORB, ExchangeFeed, HOUR, ItemNames, League, LeagueSelection,
    LeaguesFeed, NinjaFeed, Price, PriceBook, Rates, Resolved,
};
use sift_store::Cache;
use tokio::sync::watch;

pub use crate::pricing::{
    error::PricingError,
    fetch::{Age, Fetched, SystemWallClock, WallClock},
    limit::{Limiters, SharedLimiter},
    refresh::Refresher,
};
use crate::pricing::{fetch::Fetcher, refresh::earliest};

/// Fetches and caches pricing data for both games
pub struct PricingService<T, W = SystemWallClock> {
    fetcher: Arc<Fetcher<T, W>>,
    names: HashMap<Game, Arc<ItemNames>>,
    selections: Mutex<HashMap<Game, LeagueSelection>>,
}

impl<T: HttpTransport + 'static, W: WallClock> PricingService<T, W> {
    /// A service with no item names, which [`Self::exchange_rates`] needs
    #[must_use]
    pub fn new(transport: T, cache: Cache, clock: W, limiters: Limiters) -> Self {
        Self {
            fetcher: Arc::new(Fetcher::new(transport, cache, clock, limiters)),
            names: HashMap::new(),
            selections: Mutex::default(),
        }
    }

    /// Base item names of `game`, which map Currency Exchange ids to the
    /// currency names every source shares
    #[must_use]
    pub fn with_item_names(mut self, game: Game, names: ItemNames) -> Self {
        self.names.insert(game, Arc::new(names));
        self
    }

    /// The tradeable leagues of `game`
    ///
    /// # Errors
    ///
    /// Returns [`PricingError`] when the list is neither cached nor
    /// fetchable.
    pub async fn leagues(&self, game: Game) -> Result<Fetched<Vec<League>>, PricingError> {
        self.fetcher.get(LeaguesFeed::new(game)).await
    }

    /// Changes each time a league list arrives from the trade site
    ///
    /// [`Self::leagues`] serves an old list while it asks for a new one, and
    /// a [`Refresher`] renews the list and repeats a failed request, so
    /// whoever keeps a list reads it again then.
    #[must_use]
    pub fn league_lists(&self) -> watch::Receiver<u64> {
        self.fetcher.league_lists()
    }

    /// Allow background refreshes of sources that answered 4xx again, such
    /// as when the user asks to retry
    ///
    /// After a 4xx, a source's cached data is still served but only a
    /// request for missing data contacts it, because GGG counts 4xx
    /// responses as invalid requests and Sift never repeats one unasked.
    pub fn retry_rejected(&self) {
        self.fetcher.release_holds();
    }

    /// Replace the league selection of `game`, such as one restored from
    /// settings or picked by the user
    pub fn select_league(&self, game: Game, selection: LeagueSelection) {
        self.selections().insert(game, selection);
    }

    /// The selection of `game` to persist, including the league it last
    /// resolved to
    #[must_use]
    pub fn league_selection(&self, game: Game) -> LeagueSelection {
        self.selections().get(&game).cloned().unwrap_or_default()
    }

    /// The league the selection of `game` means today, with any rollover
    /// since it last resolved
    ///
    /// # Errors
    ///
    /// Returns [`PricingError::NoLeagues`] for an empty league list, or the
    /// error that kept the list from loading.
    pub async fn league(&self, game: Game) -> Result<Resolved, PricingError> {
        let leagues = self.leagues(game).await?;
        self.selections()
            .entry(game)
            .or_default()
            .resolve(&leagues.value)
            .ok_or(PricingError::NoLeagues(game))
    }

    /// poe.ninja item prices of a league
    ///
    /// `PoE2` prices come from several overviews; the book merges those that
    /// loaded, and is stale if any of them is.
    ///
    /// # Errors
    ///
    /// Returns the first error when no overview loads.
    pub async fn price_book(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> Result<Fetched<PriceBook>, PricingError> {
        let mut merged: Option<Fetched<PriceBook>> = None;
        let mut first_error = None;
        for feed in NinjaFeed::for_league(game, league) {
            match self.fetcher.get(feed).await {
                Ok(part) => merged = Some(merge(merged, &part)),
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        merged.ok_or_else(|| first_error.unwrap_or_else(|| PricingError::NoRates(league.0.clone())))
    }

    /// The poe.ninja estimate for an item of `league`, in the price book's
    /// base currency, or `None` when the book does not list it
    ///
    /// See [`PriceBook::estimate`] for how `variant` is matched. Show the
    /// result's [`Fetched::source`] credit next to the price.
    ///
    /// # Errors
    ///
    /// Returns the [`Self::price_book`] error when no prices load.
    pub async fn item_price(
        &self,
        game: Game,
        league: &LeagueId,
        name: &str,
        variant: Option<&str>,
    ) -> Result<Option<Fetched<Price>>, PricingError> {
        let book = self.price_book(game, league).await?;
        Ok(book
            .value
            .estimate(name, variant)
            .map(|price| book.map(|_| price)))
    }

    /// Currency values from GGG's Currency Exchange, in chaos for `PoE1` and
    /// exalted orbs for `PoE2`
    ///
    /// Uses the newest complete hour, or the hour before it while the newest
    /// is not yet published or has no trades in the league. The hour before
    /// is only read from the cache, never requested: once the stream has
    /// ended, GGG asks for no other request until the next hour boundary.
    ///
    /// # Errors
    ///
    /// Returns [`PricingError::NoItemNames`] without item names for `game`,
    /// else the error of the last hour tried.
    pub async fn exchange_rates(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> Result<Fetched<Rates>, PricingError> {
        let names = self
            .names
            .get(&game)
            .ok_or(PricingError::NoItemNames(game))?;
        let base = CurrencyName::from(match game {
            Game::Poe1 => CHAOS_ORB,
            Game::Poe2 => EXALTED_ORB,
        });
        let latest = ExchangeFeed::latest(game, self.fetcher.now());
        let mut last_error = PricingError::NoRates(league.0.clone());
        let attempts = [
            Some((latest, true)),
            latest.previous().map(|hour| (hour, false)),
        ];
        for (feed, may_request) in attempts.into_iter().flatten() {
            let result = if may_request {
                self.fetcher.get(feed).await
            } else {
                match self.fetcher.cached(&feed).await {
                    Some(digest) => Ok(digest),
                    None => continue,
                }
            };
            let digest = match result {
                Ok(digest) if digest.value.covers(feed.hour()) => digest,
                Ok(_) => {
                    last_error = PricingError::NotPublished(feed.hour());
                    continue;
                }
                Err(error) => {
                    last_error = error;
                    continue;
                }
            };
            match digest.value.rates(league, &base, names) {
                Some(rates) if !rates.is_empty() => return Ok(digest.map(|_| rates)),
                Some(_) => last_error = PricingError::NoRates(league.0.clone()),
                None => return Err(PricingError::NoItemNames(game)),
            }
        }
        Err(last_error)
    }

    /// Currency values from the Currency Exchange, else from poe.ninja
    ///
    /// The result's `source` says which one to credit.
    ///
    /// # Errors
    ///
    /// Returns the poe.ninja error when neither source has rates.
    pub async fn currency_rates(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> Result<Fetched<Rates>, PricingError> {
        if let Ok(rates) = self.exchange_rates(game, league).await {
            return Ok(rates);
        }
        let book = self.price_book(game, league).await?;
        Ok(book.map(|book| book.rates().clone()))
    }

    /// Renew every feed of `game` and `league` that is due; the earliest
    /// time one of them is due again
    async fn renew(&self, game: Game, league: &LeagueId) -> Option<u64> {
        let mut due = self.fetcher.renew(&LeaguesFeed::new(game)).await;
        for feed in NinjaFeed::for_league(game, league) {
            due = earliest(due, self.fetcher.renew(&feed).await);
        }
        if self.names.contains_key(&game) {
            due = earliest(due, self.renew_exchange(game).await);
        }
        due
    }

    /// Renew the newest complete Currency Exchange hour; due again at the
    /// next hour boundary at the latest, when a newer hour completes
    ///
    /// The hour before is never requested, as [`Self::exchange_rates`]
    /// explains; it stays in the cache from when it was the newest.
    async fn renew_exchange(&self, game: Game) -> Option<u64> {
        let now = self.fetcher.now();
        let next_hour = now
            .saturating_sub(now.rem_euclid(HOUR))
            .saturating_add(HOUR);
        let latest = ExchangeFeed::latest(game, now);
        earliest(Some(next_hour), self.fetcher.renew(&latest).await)
    }

    fn selections(&self) -> MutexGuard<'_, HashMap<Game, LeagueSelection>> {
        self.selections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Merge one overview into the book built so far; the oldest response and
/// the worst age describe the result
fn merge(merged: Option<Fetched<PriceBook>>, part: &Fetched<PriceBook>) -> Fetched<PriceBook> {
    let Some(mut merged) = merged else {
        return part.clone();
    };
    Arc::make_mut(&mut merged.value).merge(PriceBook::clone(&part.value));
    merged.fetched_at = merged.fetched_at.min(part.fetched_at);
    if part.age == Age::Stale {
        merged.age = Age::Stale;
    }
    merged
}
