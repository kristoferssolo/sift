//! Cached, deduplicated and rate-limited fetching of one [`Feed`]
//!
//! A response body is stored in `cache.db` behind an 8-byte little-endian
//! Unix timestamp of when it was fetched, for the feed's whole
//! [`CachePolicy::lifetime`]. Reads compare that timestamp with the
//! [`WallClock`]:
//!
//! - younger than `fresh`: served as is
//! - younger than the lifetime: served as [`Age::Stale`] while one
//!   background refresh replaces it (stale-while-revalidate); a failed
//!   refresh keeps serving it
//! - older, or absent: fetched before returning
//!
//! Each cache key has one refresh in flight at a time; concurrent callers
//! wait for it and read its result. After a failure the key cools down for
//! [`CachePolicy::retry`], and after a response that may not be cached until
//! [`Feed::retry_at`]. A 4xx also stops background refreshes of the key
//! until [`Fetcher::release_holds`], because GGG counts 4xx responses as
//! invalid requests. Every request takes a slot from its host's limiter; a
//! limiter that would hold the request back for longer than it may wait
//! cools the key down until the limiter opens again. Parsed values are kept
//! in memory so repeated reads do not parse again.
//!
//! [`Fetcher::renew`] is the scheduled counterpart of [`Fetcher::get`]: it
//! waits for the refresh instead of serving stale data, and reports when the
//! key next needs one.
use std::{
    any::Any,
    future::Future,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use sift_game::Clock;
use sift_net::{HttpRequest, HttpTransport, TokioClock};
use sift_pricing::{CachePolicy, Feed, Source};
use sift_store::Cache;
use sift_trade::{Denied, Endpoint};
use tokio::sync::watch;

use crate::pricing::{PricingError, keys::Keys, limit::Limiters, switch::Switch};

/// Unix seconds; injectable so tests can age the cache and drive the
/// refresh schedule
pub trait WallClock: Send + Sync + 'static {
    fn unix_now(&self) -> u64;

    /// Resolve once the clock reads `unix` seconds or later
    ///
    /// The default sleeps on Tokio's timer for the difference measured now,
    /// so it needs a running Tokio runtime with time enabled.
    fn sleep_until(&self, unix: u64) -> impl Future<Output = ()> + Send {
        let delay = Duration::from_secs(unix.saturating_sub(self.unix_now()));
        tokio::time::sleep(delay)
    }
}

/// The operating system's clock
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemWallClock;

impl WallClock for SystemWallClock {
    fn unix_now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }
}

/// Whether a value is within its source's fresh window
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Age {
    Fresh,
    /// Past the fresh window; a refresh was started or has failed
    Stale,
}

/// A value and where and when it came from
#[derive(Debug)]
pub struct Fetched<T> {
    pub value: Arc<T>,
    /// Who to credit next to the value
    pub source: Source,
    /// Unix seconds of the response the value was parsed from
    pub fetched_at: u64,
    pub age: Age,
}

impl<T> Clone for Fetched<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            source: self.source,
            fetched_at: self.fetched_at,
            age: self.age,
        }
    }
}

impl<T> Fetched<T> {
    /// The same provenance for a value derived from this one
    #[must_use]
    pub fn map<U>(&self, derive: impl FnOnce(&T) -> U) -> Fetched<U> {
        Fetched {
            value: Arc::new(derive(&self.value)),
            source: self.source,
            fetched_at: self.fetched_at,
            age: self.age,
        }
    }
}

pub(super) struct Fetcher<T, W> {
    transport: T,
    cache: Cache,
    clock: W,
    limiters: Limiters,
    keys: Keys,
    /// Stops background refreshes when the refresher stops
    switch: Switch,
    /// Counts the league lists that arrived
    leagues: watch::Sender<u64>,
}

impl<T: HttpTransport + 'static, W: WallClock> Fetcher<T, W> {
    pub(super) fn new(transport: T, cache: Cache, clock: W, limiters: Limiters) -> Self {
        Self {
            transport,
            cache,
            clock,
            limiters,
            keys: Keys::default(),
            switch: Switch::default(),
            leagues: watch::Sender::default(),
        }
    }

    pub(super) fn now(&self) -> u64 {
        self.clock.unix_now()
    }

    /// Allow background refreshes of sources that answered 4xx again
    pub(super) fn release_holds(&self) {
        self.keys.release_all();
    }

    pub(super) const fn clock(&self) -> &W {
        &self.clock
    }

    /// Changes with each league list that arrives, which is then in memory
    pub(super) fn league_lists(&self) -> watch::Receiver<u64> {
        self.leagues.subscribe()
    }

    pub(super) fn switch(&self) -> Switch {
        self.switch.clone()
    }

    /// Bring the feed's value up to date for a scheduled refresh
    ///
    /// Returns the Unix time the key next needs a refresh: when its value
    /// leaves the fresh window, or after a failure when the next scheduled
    /// attempt may start. Scheduled requests are at least one fresh window
    /// apart even when they fail, as the sources ask; only reads the user
    /// starts retry after the shorter [`CachePolicy::retry`]. A request the
    /// limiter or a cooldown held back was never sent, so it is tried again
    /// as soon as they allow. Returns `None`
    /// while a 4xx holds the key, since only the user may repeat such a
    /// request.
    pub(super) async fn renew<F>(&self, feed: &F) -> Option<u64>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        let key = feed.cache_key();
        let policy = feed.policy();
        if let Some(found) = self.lookup(feed, &key).await
            && found.age == Age::Fresh
        {
            return Some(self.fresh_until(found.fetched_at, policy));
        }
        if self.keys.is_held(&key) {
            return None;
        }
        if let Some(until) = self.keys.deferred(&key, self.now()) {
            return Some(until);
        }
        let flight = self.keys.flight(&key);
        let _only = flight.lock().await;
        let result = self.refresh(feed, &key).await;
        if self.keys.is_held(&key) {
            return None;
        }
        let now = self.now();
        // A failure or an uncacheable response cooled the key down
        let cooling = self.keys.cooling(&key, now);
        let error = match result {
            Ok(found) => {
                return Some(cooling.unwrap_or_else(|| self.fresh_until(found.fetched_at, policy)));
            }
            Err(error) => error,
        };
        let retry = now.saturating_add(policy.retry.as_secs());
        match error {
            // Nothing was sent: try again once the limiter or cooldown allows
            PricingError::RateLimited(_) | PricingError::CoolingDown { .. } => {
                Some(cooling.unwrap_or(retry))
            }
            _ => {
                let until = cooling
                    .unwrap_or(now)
                    .max(now.saturating_add(policy.fresh.as_secs()));
                self.keys.defer(&key, until, now);
                Some(until)
            }
        }
    }

    /// When a value fetched at `fetched_at` leaves the fresh window, at most
    /// one fresh window from now in case the clock was set back
    fn fresh_until(&self, fetched_at: u64, policy: CachePolicy) -> u64 {
        let fresh = policy.fresh.as_secs();
        fetched_at.min(self.now()).saturating_add(fresh)
    }

    /// The feed's value from memory or the cache, without a request
    pub(super) async fn cached<F>(&self, feed: &F) -> Option<Fetched<F::Output>>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        self.lookup(feed, &feed.cache_key()).await
    }

    /// The feed's value: fresh from the cache, stale while it revalidates,
    /// or fetched now
    pub(super) async fn get<F>(
        self: &Arc<Self>,
        feed: F,
    ) -> Result<Fetched<F::Output>, PricingError>
    where
        F: Feed + Send + Sync + 'static,
        F::Output: Send + Sync + 'static,
    {
        let key = feed.cache_key();
        if let Some(found) = self.lookup(&feed, &key).await {
            if found.age == Age::Stale {
                self.revalidate(feed, key);
            }
            return Ok(found);
        }
        let flight = self.keys.flight(&key);
        let _only = flight.lock().await;
        self.refresh(&feed, &key).await
    }

    /// Start one background refresh unless the key is cooling down, held
    /// after a 4xx or already refreshing, or no Tokio runtime is running
    ///
    /// The refresh lock is taken before spawning, so stale reads in quick
    /// succession schedule one task.
    fn revalidate<F>(self: &Arc<Self>, feed: F, key: String)
    where
        F: Feed + Send + Sync + 'static,
        F::Output: Send + Sync + 'static,
    {
        if self.keys.cooling(&key, self.now()).is_some() || self.keys.is_held(&key) {
            return;
        }
        let Some(closed) = self.switch.on_close() else {
            return;
        };
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let Ok(only) = self.keys.flight(&key).try_lock_owned() else {
            return;
        };
        let this = Arc::clone(self);
        // The result lands in the cache; a failure already started the
        // cooldown and the stale value keeps being served. Closing the
        // service drops the refresh, which abandons its request.
        runtime.spawn(async move {
            tokio::select! {
                () = closed => {}
                _ = this.refresh(&feed, &key) => {}
            }
            drop(only);
        });
    }

    /// Fetch unless a concurrent refresh already made the value fresh
    ///
    /// The caller holds the key's refresh lock.
    async fn refresh<F>(&self, feed: &F, key: &str) -> Result<Fetched<F::Output>, PricingError>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        if let Some(found) = self.lookup(feed, key).await
            && found.age == Age::Fresh
        {
            return Ok(found);
        }
        let now = self.now();
        if let Some(until) = self.keys.cooling(key, now) {
            return Err(PricingError::CoolingDown { until });
        }
        let result = self.fetch(feed, key).await;
        if let Err(error) = &result {
            let mut until = now.saturating_add(feed.policy().retry.as_secs());
            match error {
                // GGG counts 4xx as invalid requests: never repeat one unasked
                PricingError::Status { completion, .. } if !completion.allows_automatic_retry() => {
                    tracing::warn!(key, %error, "pricing source rejected the request; held until retried");
                    self.keys.hold(key);
                }
                // Waiting never passes a challenge; the user must
                PricingError::RateLimited(Denied::Challenged) => {
                    tracing::warn!(
                        key,
                        "pricing source asks for a browser challenge; held until retried"
                    );
                    self.keys.hold(key);
                }
                // Try again once the limiter opens, not before
                PricingError::RateLimited(Denied::Wait { until: opens, .. }) => {
                    until = until.max(unix_at(now, *opens));
                }
                _ => {}
            }
            tracing::debug!(key, %error, retry_at = until, "pricing refresh failed");
            self.keys.cool(key, until, now);
        }
        result
    }

    async fn fetch<F>(&self, feed: &F, key: &str) -> Result<Fetched<F::Output>, PricingError>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        // Dropping this future before the response arrives abandons the
        // permit through its guard
        let permit = self
            .limiters
            .acquire(feed.host(), &Endpoint::new(feed.endpoint()))
            .await?;
        let request = HttpRequest::get(feed.url()).header("Accept", "application/json");
        let response = self.transport.send(request).await?;
        let completion = permit.complete(response.status, response.headers.as_slice());
        if response.status != 200 {
            return Err(PricingError::Status {
                status: response.status,
                completion,
            });
        }

        let value = Arc::new(feed.parse(&response.body)?);
        let fetched_at = self.now();
        if feed.is_cacheable(&value) {
            let mut entry = fetched_at.to_le_bytes().to_vec();
            entry.extend_from_slice(&response.body);
            // cache.db is disposable: a failed write only costs a request
            // after the in-memory copy is gone
            let _ = self.cache.put(key, entry, feed.policy().lifetime()).await;
            self.remember(key, fetched_at, feed.policy(), &value);
            if feed.source() == Source::Leagues {
                self.leagues
                    .send_modify(|count| *count = count.wrapping_add(1));
            }
        } else {
            let until = feed.retry_at(&value, fetched_at);
            self.keys.cool(key, until, fetched_at);
        }
        Ok(Fetched {
            value,
            source: feed.source(),
            fetched_at,
            age: Age::Fresh,
        })
    }

    /// The value in memory or in `cache.db`, unless it outlived the policy
    async fn lookup<F>(&self, feed: &F, key: &str) -> Option<Fetched<F::Output>>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        let policy = feed.policy();
        if let Some((fetched_at, value)) = self.keys.value(key)
            && let Ok(value) = value.downcast::<F::Output>()
            && let Some(age) = self.age(fetched_at, policy)
        {
            return Some(Fetched {
                value,
                source: feed.source(),
                fetched_at,
                age,
            });
        }

        // A failed read is a miss: cache.db is disposable and must never
        // stop pricing
        let entry = self.cache.get(key).await.ok().flatten()?;
        let (stamp, body) = entry.split_first_chunk::<8>()?;
        let fetched_at = u64::from_le_bytes(*stamp);
        let age = self.age(fetched_at, policy)?;
        // A body this build cannot parse is a miss as well
        let value = Arc::new(feed.parse(body).ok()?);
        self.remember(key, fetched_at, policy, &value);
        Some(Fetched {
            value,
            source: feed.source(),
            fetched_at,
            age,
        })
    }

    /// The age of a response fetched at `fetched_at`, or `None` once it
    /// outlived the policy
    ///
    /// A timestamp from the future (a clock set back) counts as fresh.
    fn age(&self, fetched_at: u64, policy: CachePolicy) -> Option<Age> {
        let age = self.now().saturating_sub(fetched_at);
        match () {
            () if age < policy.fresh.as_secs() => Some(Age::Fresh),
            () if age < policy.lifetime().as_secs() => Some(Age::Stale),
            () => None,
        }
    }

    fn remember<V: Send + Sync + 'static>(
        &self,
        key: &str,
        fetched_at: u64,
        policy: CachePolicy,
        value: &Arc<V>,
    ) {
        let expires_at = fetched_at.saturating_add(policy.lifetime().as_secs());
        let value: Arc<dyn Any + Send + Sync> = value.clone();
        self.keys
            .remember(key, fetched_at, expires_at, value, self.now());
    }
}

/// The Unix time, at `now`, of a limiter instant, rounded up
fn unix_at(now: u64, at: Instant) -> u64 {
    let wait = at.saturating_duration_since(TokioClock.now());
    let seconds = wait
        .as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0));
    now.saturating_add(seconds)
}
