//! One rate limiter per pricing host
//!
//! Every request reserves a slot in its host's [`RateLimiter`] before it is
//! sent. GGG hosts name their policies in `X-Rate-Limit-*` headers; a host
//! that names none (a CDN, poe.ninja) is limited to one request in flight
//! and a pause after each response, the limiter's discovery behaviour.
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use sift_game::SystemClock;
use sift_pricing::Host;
use sift_trade::{Completion, Denied, Endpoint, Headers, LimiterConfig, Permit, RateLimiter};

use crate::pricing::PricingError;

/// A limiter shared between services that call the same host
pub type SharedLimiter = Arc<Mutex<RateLimiter<SystemClock>>>;

/// The longest a request waits for its slot before giving up
const MAX_WAIT: Duration = Duration::from_secs(30);
/// How often a request blocked by another one in flight checks again
const POLL: Duration = Duration::from_millis(100);
/// Pause between poe.ninja requests; shorter than the GGG default so a
/// `PoE2` price book's few overviews load within seconds
const NINJA_SPACING: Duration = Duration::from_secs(1);

/// The rate limiters of every pricing host
#[derive(Clone)]
pub struct Limiters {
    path_of_exile: SharedLimiter,
    poe_cdn: SharedLimiter,
    poe_ninja: SharedLimiter,
}

impl Default for Limiters {
    fn default() -> Self {
        let ninja = LimiterConfig {
            discovery_backoff: NINJA_SPACING,
            ..LimiterConfig::default()
        };
        Self {
            path_of_exile: shared(LimiterConfig::default()),
            poe_cdn: shared(LimiterConfig::default()),
            poe_ninja: shared(ninja),
        }
    }
}

fn shared(config: LimiterConfig) -> SharedLimiter {
    Arc::new(Mutex::new(RateLimiter::with_config(SystemClock, config)))
}

impl Limiters {
    /// Every host with the same tuning
    #[must_use]
    pub fn with_config(config: LimiterConfig) -> Self {
        Self {
            path_of_exile: shared(config),
            poe_cdn: shared(config),
            poe_ninja: shared(config),
        }
    }

    /// Share the `www.pathofexile.com` limiter with another service, such as
    /// the trade client, because GGG counts that host's requests together
    #[must_use]
    pub fn with_path_of_exile(mut self, limiter: SharedLimiter) -> Self {
        self.path_of_exile = limiter;
        self
    }

    #[must_use]
    pub const fn get(&self, host: Host) -> &SharedLimiter {
        match host {
            Host::PathOfExile => &self.path_of_exile,
            Host::PoeCdn => &self.poe_cdn,
            Host::PoeNinja => &self.poe_ninja,
        }
    }

    /// Wait for a slot, up to [`MAX_WAIT`]
    pub(super) async fn acquire(
        &self,
        host: Host,
        endpoint: &Endpoint,
    ) -> Result<Permit, PricingError> {
        let deadline = later(Instant::now(), MAX_WAIT);
        loop {
            let acquired = lock(self.get(host)).acquire(endpoint);
            let denied = match acquired {
                Ok(permit) => return Ok(permit),
                Err(denied) => denied,
            };
            let until = match denied {
                Denied::Wait { until, .. } => until,
                Denied::Discovering | Denied::InFlight => later(Instant::now(), POLL),
                Denied::Challenged => return Err(PricingError::RateLimited(denied)),
            };
            if until > deadline {
                return Err(PricingError::RateLimited(denied));
            }
            tokio::time::sleep_until(until.into()).await;
        }
    }

    /// Report a response and return how the limiter classified it
    pub(super) fn complete<H: Headers + ?Sized>(
        &self,
        host: Host,
        permit: Permit,
        status: u16,
        headers: &H,
    ) -> Completion {
        lock(self.get(host))
            .complete(permit, status, headers)
            .completion
    }

    pub(super) fn abandon(&self, host: Host, permit: Permit) {
        lock(self.get(host)).abandon(permit);
    }
}

fn lock(limiter: &SharedLimiter) -> MutexGuard<'_, RateLimiter<SystemClock>> {
    limiter.lock().unwrap_or_else(PoisonError::into_inner)
}

fn later(at: Instant, by: Duration) -> Instant {
    at.checked_add(by).unwrap_or(at)
}
