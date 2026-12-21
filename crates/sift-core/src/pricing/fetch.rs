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
//! wait for it and read its result. After a failure, or a response that may
//! not be cached, the key cools down for [`CachePolicy::retry`] before the
//! next request. Every request also takes a slot from its host's limiter.
//! Parsed values are kept in memory so repeated reads do not parse again.
use std::{
    any::Any,
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use sift_net::{HttpRequest, HttpTransport};
use sift_pricing::{CachePolicy, Feed, Source};
use sift_store::Cache;
use sift_trade::Endpoint;

use crate::pricing::{PricingError, limit::Limiters};

/// Unix seconds; injectable so tests can age the cache
pub trait WallClock: Send + Sync + 'static {
    fn unix_now(&self) -> u64;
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

/// A parsed value kept in memory
struct Memo {
    fetched_at: u64,
    value: Arc<dyn Any + Send + Sync>,
}

type Flight = Arc<tokio::sync::Mutex<()>>;

pub(super) struct Fetcher<T, W> {
    transport: T,
    cache: Cache,
    clock: W,
    limiters: Limiters,
    memo: Mutex<HashMap<String, Memo>>,
    flights: Mutex<HashMap<String, Flight>>,
    cooldowns: Mutex<HashMap<String, u64>>,
}

impl<T: HttpTransport + 'static, W: WallClock> Fetcher<T, W> {
    pub(super) fn new(transport: T, cache: Cache, clock: W, limiters: Limiters) -> Self {
        Self {
            transport,
            cache,
            clock,
            limiters,
            memo: Mutex::default(),
            flights: Mutex::default(),
            cooldowns: Mutex::default(),
        }
    }

    pub(super) fn now(&self) -> u64 {
        self.clock.unix_now()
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
        self.refresh(&feed, &key).await
    }

    /// Start one background refresh unless the key is cooling down or
    /// already refreshing, or no Tokio runtime is running
    fn revalidate<F>(self: &Arc<Self>, feed: F, key: String)
    where
        F: Feed + Send + Sync + 'static,
        F::Output: Send + Sync + 'static,
    {
        if self.cooling(&key).is_some() || self.flight(&key).try_lock().is_err() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let this = Arc::clone(self);
        // The result lands in the cache; a failure already started the
        // cooldown and the stale value keeps being served
        runtime.spawn(async move { this.refresh(&feed, &key).await.map(|_| ()) });
    }

    /// Fetch unless a concurrent refresh already made the value fresh
    async fn refresh<F>(&self, feed: &F, key: &str) -> Result<Fetched<F::Output>, PricingError>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        let flight = self.flight(key);
        let _only = flight.lock().await;
        if let Some(found) = self.lookup(feed, key).await
            && found.age == Age::Fresh
        {
            return Ok(found);
        }
        if let Some(until) = self.cooling(key) {
            return Err(PricingError::CoolingDown { until });
        }
        let result = self.fetch(feed, key).await;
        if result.is_err() {
            self.cool(key, feed.policy());
        }
        result
    }

    async fn fetch<F>(&self, feed: &F, key: &str) -> Result<Fetched<F::Output>, PricingError>
    where
        F: Feed + Sync,
        F::Output: Send + Sync + 'static,
    {
        let host = feed.host();
        let permit = self
            .limiters
            .acquire(host, &Endpoint::new(feed.endpoint()))
            .await?;
        let request = HttpRequest::get(feed.url()).header("Accept", "application/json");
        let response = match self.transport.send(request).await {
            Ok(response) => response,
            Err(error) => {
                self.limiters.abandon(host, permit);
                return Err(error.into());
            }
        };
        let completion =
            self.limiters
                .complete(host, permit, response.status, response.headers.as_slice());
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
            self.remember(key, fetched_at, &value);
        } else {
            self.cool(key, feed.policy());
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
        let memo = lock(&self.memo)
            .get(key)
            .map(|memo| (memo.fetched_at, Arc::clone(&memo.value)));
        if let Some((fetched_at, value)) = memo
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
        self.remember(key, fetched_at, &value);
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

    fn remember<V: Send + Sync + 'static>(&self, key: &str, fetched_at: u64, value: &Arc<V>) {
        let value: Arc<dyn Any + Send + Sync> = value.clone();
        lock(&self.memo).insert(key.to_owned(), Memo { fetched_at, value });
    }

    fn flight(&self, key: &str) -> Flight {
        Arc::clone(lock(&self.flights).entry(key.to_owned()).or_default())
    }

    /// Until when the key cools down, if it does
    fn cooling(&self, key: &str) -> Option<u64> {
        let now = self.now();
        lock(&self.cooldowns)
            .get(key)
            .copied()
            .filter(|until| *until > now)
    }

    fn cool(&self, key: &str, policy: CachePolicy) {
        let until = self.now().saturating_add(policy.retry.as_secs());
        lock(&self.cooldowns).insert(key.to_owned(), until);
    }
}

fn lock<V>(mutex: &Mutex<V>) -> MutexGuard<'_, V> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
