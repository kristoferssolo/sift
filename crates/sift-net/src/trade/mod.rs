//! The trade price check flow: one search, then one fetch of the cheapest
//! listings
//!
//! Every request takes one permit from the game's [`RateLimiter`] and gives
//! it back with the response, or abandons it when no response arrives. The
//! flow never retries: GGG counts every 4xx as an invalid request, and one
//! key press may cause only one price check (ADR 0008).
//!
//! A new price check cancels the one in flight. A cancelled check that
//! still waits for a permit stops without sending; one whose request is on
//! the wire abandons it, so the limiter counts the hit the server may have
//! seen. Dropping a check's future has the same effect, so aborting its task
//! is safe too.

mod cancel;

use std::{
    fmt,
    ops::Range,
    pin::pin,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use sift_game::{Clock, LeagueId};
use sift_trade::{
    ApiMethod, ApiRequest, Completion, Denied, Endpoint, FETCH_LIMIT, FetchResult, Permit,
    QueryError, RateLimiter, ResponseError, SearchResult, Throttle, TradeApi, TradeQuery,
    WaitReason, check,
};
use thiserror::Error;
use tokio::sync::{Notify, watch};

use crate::{
    HttpTransport,
    error::TransportError,
    message::{HttpRequest, HttpResponse},
    trade::cancel::{Cancel, Cancelled},
};

/// A [`Clock`] that reads Tokio's time, so the limiter and the flow's
/// sleeps agree, including under `tokio::time::pause`
#[derive(Clone, Copy, Debug, Default)]
pub struct TokioClock;

impl Clock for TokioClock {
    fn now(&self) -> Instant {
        tokio::time::Instant::now().into_std()
    }
}

/// Tuning of a [`TradeClient`]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientConfig {
    /// Longest total wait for one request's permit; past it the request
    /// fails with [`TradeError::RateLimited`] or [`TradeError::Busy`]
    /// instead of waiting
    pub max_wait: Duration,
    /// Listings a price check fetches, at most [`FETCH_LIMIT`]
    pub fetch: usize,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            max_wait: Duration::from_secs(10),
            fetch: FETCH_LIMIT,
        }
    }
}

/// Why a price check produced no result
#[derive(Debug, Error)]
pub enum TradeError {
    #[error(transparent)]
    Query(#[from] QueryError),
    #[error(transparent)]
    Response(#[from] ResponseError),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("a newer price check replaced this one")]
    Cancelled,
    #[error("the trade site asks for a browser challenge; open it in a browser")]
    Challenged,
    #[error("rate limited for longer than the wait limit ({reason:?})")]
    RateLimited { until: Instant, reason: WaitReason },
    #[error("requests in flight held the limiter for longer than the wait limit")]
    Busy,
    #[error("the trade API answered 429")]
    Throttled(Throttle),
}

impl From<Cancelled> for TradeError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

/// A search and the listings fetched for it
#[derive(Debug)]
pub struct PriceCheck {
    pub search: SearchResult,
    pub listings: FetchResult,
    /// How many of the search's ids were fetched; `listings` can hold fewer,
    /// as some are sold by then
    pub fetched: usize,
}

/// Runs price checks against one game's trade API
pub struct TradeClient<T> {
    transport: T,
    api: TradeApi,
    config: ClientConfig,
    limiter: Mutex<RateLimiter<TokioClock>>,
    /// Woken whenever a permit is completed or abandoned
    released: Notify,
    generation: watch::Sender<u64>,
}

impl<T> fmt::Debug for TradeClient<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TradeClient")
            .field("api", &self.api)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl<T: HttpTransport> TradeClient<T> {
    #[must_use]
    pub fn new(transport: T, api: TradeApi, limiter: RateLimiter<TokioClock>) -> Self {
        Self::with_config(transport, api, limiter, ClientConfig::default())
    }

    #[must_use]
    pub fn with_config(
        transport: T,
        api: TradeApi,
        limiter: RateLimiter<TokioClock>,
        config: ClientConfig,
    ) -> Self {
        Self {
            transport,
            api,
            config,
            limiter: Mutex::new(limiter),
            released: Notify::new(),
            generation: watch::Sender::new(0),
        }
    }

    #[must_use]
    pub const fn api(&self) -> TradeApi {
        self.api
    }

    #[must_use]
    pub const fn transport(&self) -> &T {
        &self.transport
    }

    /// Run `f` on the limiter, such as to export or restore penalties or to
    /// clear a passed challenge
    pub fn with_limiter<R>(&self, f: impl FnOnce(&mut RateLimiter<TokioClock>) -> R) -> R {
        f(&mut self.limiter())
    }

    /// Cancel the price check in flight, if any
    pub fn cancel(&self) {
        self.advance();
    }

    /// Start a new generation and return its number, read in the same step
    /// so a concurrent start cannot hand two flows one number
    fn advance(&self) -> u64 {
        let mut next = 0;
        self.generation.send_modify(|generation| {
            *generation = generation.wrapping_add(1);
            next = *generation;
        });
        next
    }

    /// Cancel the flow in flight and join a new generation
    fn start(&self) -> Cancel {
        // Subscribed first, so every later generation is seen
        let receiver = self.generation.subscribe();
        let generation = self.advance();
        Cancel::new(receiver, generation)
    }

    /// Search `league` for `query`, then fetch the first listings
    ///
    /// Cancels the check in flight as soon as it is called, not when the
    /// returned future is first polled, so the last call wins however the
    /// futures are scheduled. A search without matches sends no fetch.
    ///
    /// # Errors
    ///
    /// Returns a [`TradeError`]; no error is retried.
    pub fn price_check<'a>(
        &'a self,
        league: &LeagueId,
        query: &TradeQuery,
    ) -> impl Future<Output = Result<PriceCheck, TradeError>> + use<'a, T> {
        let cancel = self.start();
        let request = self.api.search(league, query);
        async move { self.run(request?, cancel).await }
    }

    async fn run(&self, request: ApiRequest, mut cancel: Cancel) -> Result<PriceCheck, TradeError> {
        let response = self.send(request, &mut cancel).await?;
        let search = SearchResult::parse(response.status, &response.body)?;
        let count = self.config.fetch.min(FETCH_LIMIT);
        let ids = search.ids.get(..count).unwrap_or(&search.ids);
        let fetched = ids.len();
        let listings = if ids.is_empty() {
            FetchResult::default()
        } else {
            let request = self.api.fetch(&search.id, ids)?;
            self.fetch_listings(request, &mut cancel).await?
        };
        Ok(PriceCheck {
            search,
            listings,
            fetched,
        })
    }

    /// Fetch more listings of `search`, such as when the user scrolls
    ///
    /// Belongs to the price check that is current when this is called, not
    /// when the returned future is first polled, so a newer one cancels it.
    ///
    /// # Errors
    ///
    /// Returns [`QueryError::FetchCount`] for an empty range or one longer
    /// than [`FETCH_LIMIT`], and any other [`TradeError`] of the request.
    pub fn fetch<'a>(
        &'a self,
        search: &SearchResult,
        range: Range<usize>,
    ) -> impl Future<Output = Result<FetchResult, TradeError>> + use<'a, T> {
        let mut cancel = self.current();
        let ids = search.ids.get(range).unwrap_or_default();
        let request = self.api.fetch(&search.id, ids);
        async move { self.fetch_listings(request?, &mut cancel).await }
    }

    async fn fetch_listings(
        &self,
        request: ApiRequest,
        cancel: &mut Cancel,
    ) -> Result<FetchResult, TradeError> {
        let response = self.send(request, cancel).await?;
        Ok(FetchResult::parse(response.status, &response.body)?)
    }

    fn current(&self) -> Cancel {
        let receiver = self.generation.subscribe();
        let generation = *receiver.borrow();
        Cancel::new(receiver, generation)
    }

    fn limiter(&self) -> MutexGuard<'_, RateLimiter<TokioClock>> {
        self.limiter.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Send one request under one permit and classify its response
    async fn send(
        &self,
        request: ApiRequest,
        cancel: &mut Cancel,
    ) -> Result<HttpResponse, TradeError> {
        let permit = self.permit(&request.endpoint, cancel).await?;
        // No await between taking the permit and the send's first poll, so a
        // cancelled flow abandons only requests that may have gone out
        let held = Held {
            client: self,
            permit: Some(permit),
        };
        let response = cancel.race(self.transport.send(http(request))).await??;
        match held.complete(&response) {
            Some(Completion::Throttled(throttle)) => Err(TradeError::Throttled(throttle)),
            Some(Completion::Rejected { .. } | Completion::ServerError { .. }) => {
                Err(check(response.status, &response.body)
                    .err()
                    .unwrap_or(ResponseError::Status(response.status))
                    .into())
            }
            Some(Completion::Success) | None => Ok(response),
        }
    }

    /// Wait for a permit for `endpoint`, at most [`ClientConfig::max_wait`]
    /// in total
    async fn permit(&self, endpoint: &Endpoint, cancel: &mut Cancel) -> Result<Permit, TradeError> {
        let now = TokioClock.now();
        // A wait limit too large for the clock fails closed
        let deadline = now.checked_add(self.config.max_wait).unwrap_or(now);
        loop {
            if cancel.is_cancelled() {
                return Err(TradeError::Cancelled);
            }
            // Registered before acquiring, so a release in between still
            // wakes this flow
            let mut released = pin!(self.released.notified());
            released.as_mut().enable();
            let acquired = self.limiter().acquire(endpoint);
            match acquired {
                Ok(permit) => return Ok(permit),
                Err(Denied::Challenged) => return Err(TradeError::Challenged),
                Err(Denied::InFlight | Denied::Discovering) => {
                    let deadline = tokio::time::Instant::from_std(deadline);
                    let wait = tokio::time::timeout_at(deadline, released);
                    cancel.race(wait).await?.map_err(|_| TradeError::Busy)?;
                }
                Err(Denied::Wait { until, reason }) => {
                    if until > deadline {
                        return Err(TradeError::RateLimited { until, reason });
                    }
                    let until = tokio::time::Instant::from_std(until);
                    cancel.race(tokio::time::sleep_until(until)).await?;
                }
            }
        }
    }
}

/// A permit that is abandoned unless its response is reported
struct Held<'a, T> {
    client: &'a TradeClient<T>,
    permit: Option<Permit>,
}

impl<T> Held<'_, T> {
    /// Report the response; `None` only if the permit was already returned
    fn complete(mut self, response: &HttpResponse) -> Option<Completion> {
        let permit = self.permit.take()?;
        let outcome = self
            .limiter()
            .complete(permit, response.status, &response.headers);
        self.client.released.notify_waiters();
        Some(outcome.completion)
    }

    fn limiter(&self) -> MutexGuard<'_, RateLimiter<TokioClock>> {
        self.client
            .limiter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T> Drop for Held<'_, T> {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            self.limiter().abandon(permit);
            self.client.released.notify_waiters();
        }
    }
}

fn http(request: ApiRequest) -> HttpRequest {
    let http = match (request.method, request.body) {
        (ApiMethod::Post, body) => HttpRequest::post(request.url, body.unwrap_or_default())
            .header("Content-Type", "application/json"),
        (ApiMethod::Get, _) => HttpRequest::get(request.url),
    };
    http.header("Accept", "application/json")
}

#[cfg(test)]
mod tests {
    use sift_game::Game;

    use super::*;
    use crate::FixtureTransport;

    #[test]
    fn each_start_owns_its_generation() {
        let client = TradeClient::new(
            FixtureTransport::default(),
            TradeApi::new(Game::Poe1),
            RateLimiter::new(TokioClock),
        );
        let first = client.start();
        let second = client.start();
        assert!(first.is_cancelled());
        assert!(!second.is_cancelled());
        client.cancel();
        assert!(second.is_cancelled());
    }
}
