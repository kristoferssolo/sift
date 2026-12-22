//! One rate limiter per pricing host
//!
//! Every request reserves a slot in its host's [`RateLimiter`] before it is
//! sent. GGG hosts name their policies in `X-Rate-Limit-*` headers; a host
//! that names none (a CDN, poe.ninja) is limited to one request in flight
//! and a pause after each response, the limiter's discovery behaviour.
//!
//! The limiters read Tokio's clock, as the trade client's does, so their
//! waits and the sleeps that honour them agree, including in tests that
//! pause time.
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use sift_game::Clock;
use sift_net::TokioClock;
use sift_pricing::Host;
use sift_trade::{Completion, Denied, Endpoint, Headers, LimiterConfig, Permit, RateLimiter};

use crate::pricing::PricingError;

/// A limiter shared between services that call the same host
pub type SharedLimiter = Arc<Mutex<RateLimiter<TokioClock>>>;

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
    Arc::new(Mutex::new(RateLimiter::with_config(TokioClock, config)))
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
    ) -> Result<PermitGuard<'_>, PricingError> {
        let deadline = later(TokioClock.now(), MAX_WAIT);
        loop {
            let acquired = lock(self.get(host)).acquire(endpoint);
            let denied = match acquired {
                Ok(permit) => {
                    return Ok(PermitGuard {
                        limiters: self,
                        host,
                        permit: Some(permit),
                    });
                }
                Err(denied) => denied,
            };
            let until = match denied {
                Denied::Wait { until, .. } => until,
                Denied::Discovering | Denied::InFlight => later(TokioClock.now(), POLL),
                Denied::Challenged => return Err(PricingError::RateLimited(denied)),
            };
            if until > deadline {
                return Err(PricingError::RateLimited(denied));
            }
            tokio::time::sleep_until(until.into()).await;
        }
    }
}

/// A reserved slot that is abandoned unless completed, so a cancelled
/// request never keeps its host's slot
pub(super) struct PermitGuard<'a> {
    limiters: &'a Limiters,
    host: Host,
    /// Taken by `complete` or on drop
    permit: Option<Permit>,
}

impl PermitGuard<'_> {
    /// Report the response and return how the limiter classified it
    pub(super) fn complete<H: Headers + ?Sized>(mut self, status: u16, headers: &H) -> Completion {
        self.permit.take().map_or(
            // Unreachable: only `complete`, which consumes the guard, and
            // `drop` take the permit
            Completion::Success,
            |permit| {
                lock(self.limiters.get(self.host))
                    .complete(permit, status, headers)
                    .completion
            },
        )
    }
}

impl Drop for PermitGuard<'_> {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            lock(self.limiters.get(self.host)).abandon(permit);
        }
    }
}

fn lock(limiter: &SharedLimiter) -> MutexGuard<'_, RateLimiter<TokioClock>> {
    limiter.lock().unwrap_or_else(PoisonError::into_inner)
}

fn later(at: Instant, by: Duration) -> Instant {
    at.checked_add(by).unwrap_or(at)
}
