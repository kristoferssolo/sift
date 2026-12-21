//! Sans-IO rate limiter that mirrors GGG's advertised buckets per policy
//!
//! Each policy named by `X-Rate-Limit-Policy` keeps, for every bucket of
//! every rule, a sliding log of our completed hits plus a count of requests
//! still in flight. A request reserves a slot in every bucket before it is
//! sent and holds it until its response arrives; its hit is then logged at
//! the response time, which is never earlier than the server counted it.
//! Every response also brings our view in line with the server's state
//! headers. Endpoints are mapped to the policy their responses name, so
//! endpoints that share a policy share its buckets.
//!
//! An endpoint whose policy is unknown sends one discovery request at a time,
//! and only while no other discovery is in flight. Because the discovery may
//! turn out to belong to any policy already known, it waits for and reserves
//! a slot in every known policy.

mod outcome;
mod snapshot;
mod sync;
mod window;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use sift_game::Clock;

pub use crate::limiter::{
    outcome::{Completion, Denied, Endpoint, Outcome, Permit, Throttle, WaitReason},
    snapshot::{PenaltySnapshot, PolicySnapshot, RuleSnapshot, SNAPSHOT_VERSION, WindowSnapshot},
};
use crate::{
    headers::{Headers, RateLimitHeaders},
    limiter::window::{Reporter, Slot, Window},
};

/// Status code of a rate-limited response
const TOO_MANY_REQUESTS: u16 = 429;
/// Cap for a wait that would overflow [`Instant`]; long enough to be
/// permanent for a desktop session, and it fails closed
const MAX_WAIT: Duration = Duration::from_hours(24 * 365);

/// `at + by`, or `at` plus [`MAX_WAIT`] when the sum is not representable,
/// so huge header values lock instead of overflowing past the lock
fn later(at: Instant, by: Duration) -> Instant {
    at.checked_add(by)
        .or_else(|| at.checked_add(by.min(MAX_WAIT)))
        .unwrap_or(at)
}

/// Tuning of a [`RateLimiter`]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LimiterConfig {
    /// Extra time a hit counts beyond its bucket's period, for the server's
    /// unknown window alignment
    pub margin: Duration,
    /// Pause before the next discovery after one ended without naming a
    /// policy
    pub discovery_backoff: Duration,
}

impl Default for LimiterConfig {
    fn default() -> Self {
        Self {
            margin: Duration::from_secs(1),
            discovery_backoff: Duration::from_secs(5),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Policy {
    rules: Vec<RuleWindows>,
    locked_until: Option<Instant>,
    /// Requests that reserved a slot in this policy and have not completed;
    /// each holds one slot in every bucket until it does
    in_flight: usize,
}

#[derive(Clone, Debug)]
struct RuleWindows {
    name: String,
    windows: Vec<Window>,
}

/// Rate limiter for one host
///
/// The `PoE1` and `PoE2` trade hosts count separately, so each gets its own
/// limiter. The limiter never sends anything itself: callers ask for a
/// [`Permit`] with [`Self::acquire`], send the request, and report the
/// response with [`Self::complete`] or its absence with [`Self::abandon`].
#[derive(Debug)]
pub struct RateLimiter<C> {
    clock: C,
    config: LimiterConfig,
    endpoints: HashMap<Endpoint, String>,
    policies: HashMap<String, Policy>,
    discovering: bool,
    discovery_after: Option<Instant>,
    host_locked_until: Option<Instant>,
    challenged: bool,
    /// Requests completed or abandoned so far, which numbers each one
    completed: u64,
}

impl<C: Clock> RateLimiter<C> {
    pub fn new(clock: C) -> Self {
        Self::with_config(clock, LimiterConfig::default())
    }

    pub fn with_config(clock: C, config: LimiterConfig) -> Self {
        Self {
            clock,
            config,
            endpoints: HashMap::new(),
            policies: HashMap::new(),
            discovering: false,
            discovery_after: None,
            host_locked_until: None,
            challenged: false,
            completed: 0,
        }
    }

    /// The policy an endpoint is mapped to, once a response named it
    #[must_use]
    pub fn policy_of(&self, endpoint: &Endpoint) -> Option<&str> {
        self.endpoints.get(endpoint).map(String::as_str)
    }

    /// Reserve a slot for one request to `endpoint`
    ///
    /// The slot stays taken until the permit is completed or abandoned, and
    /// the hit counts from then on for its bucket's period.
    ///
    /// # Errors
    ///
    /// Returns [`Denied`] when the request may not be sent yet.
    pub fn acquire(&mut self, endpoint: &Endpoint) -> Result<Permit, Denied> {
        let now = self.clock.now();
        if self.challenged {
            return Err(Denied::Challenged);
        }
        let known = self.endpoints.get(endpoint).cloned();
        if known.is_none() && self.discovering {
            return Err(Denied::Discovering);
        }

        let mut wait = Wait::default();
        wait.until(self.host_locked_until, now, WaitReason::EdgeBlock);
        if known.is_none() {
            wait.until(self.discovery_after, now, WaitReason::DiscoveryBackoff);
        }
        let mut held = false;
        let margin = self.config.margin;
        let targets = self
            .policies
            .iter_mut()
            .filter(|(name, _)| known.as_ref().is_none_or(|known| known == *name));
        for (_, policy) in targets {
            wait.until(policy.locked_until, now, WaitReason::Penalty);
            let in_flight = policy.in_flight;
            for window in policy.windows_mut() {
                window.prune(now, margin);
                match window.next_free(now, margin, in_flight) {
                    Slot::Free => {}
                    Slot::At(until) => wait.until(Some(until), now, WaitReason::Bucket),
                    Slot::AfterCompletion => held = true,
                }
            }
        }
        if let Some((until, reason)) = wait.0 {
            return Err(Denied::Wait { until, reason });
        }
        if held {
            return Err(Denied::InFlight);
        }

        let reserved: Vec<String> = self
            .policies
            .iter_mut()
            .filter(|(name, _)| known.as_ref().is_none_or(|known| known == *name))
            .map(|(name, policy)| {
                policy.in_flight = policy.in_flight.saturating_add(1);
                name.clone()
            })
            .collect();
        let discovery = known.is_none();
        self.discovering |= discovery;
        Ok(Permit {
            endpoint: endpoint.clone(),
            discovery,
            reserved,
            sent_after: self.completed,
        })
    }

    /// Report the response to a permitted request
    ///
    /// Logs the request's hit, maps the endpoint to the policy the response
    /// names, syncs that policy's buckets with the server's state and applies
    /// any penalty a 429 or an active restriction implies.
    pub fn complete<H: Headers + ?Sized>(
        &mut self,
        permit: Permit,
        status: u16,
        headers: &H,
    ) -> Outcome {
        let now = self.clock.now();
        let (parsed, malformed_headers) = match RateLimitHeaders::parse(headers) {
            Ok(parsed) => (parsed, None),
            Err(error) => (None, Some(error)),
        };
        let reporter = Reporter {
            sent_after: permit.sent_after,
            completion: self.release(&permit, now),
        };
        self.end_discovery(&permit, parsed.is_some(), now);
        if let Some(parsed) = &parsed {
            // A request that reserved nothing in the policy it turned out to
            // belong to still counts there, even if the state headers omit it
            let unlogged = !permit.reserved.contains(&parsed.policy);
            self.sync_policy(parsed, now, reporter, unlogged);
            self.endpoints
                .insert(permit.endpoint, parsed.policy.clone());
        }
        let completion = match status {
            TOO_MANY_REQUESTS => {
                Completion::Throttled(self.throttle(parsed.as_ref(), headers, now))
            }
            0..400 => Completion::Success,
            400..500 => Completion::Rejected { status },
            _ => Completion::ServerError { status },
        };
        Outcome {
            completion,
            malformed_headers,
        }
    }

    /// Give back a permit whose request got no response, such as after a
    /// timeout or a connection error
    ///
    /// Its hit counts from now, because the server may have seen the request.
    pub fn abandon(&mut self, permit: Permit) {
        let now = self.clock.now();
        self.release(&permit, now);
        self.end_discovery(&permit, false, now);
        // Consumed so the same permit cannot be completed later
        drop(permit);
    }

    /// Clear a Cloudflare challenge after the user passed it in a browser
    pub const fn resolve_challenge(&mut self) {
        self.challenged = false;
    }

    /// Free the permit's reservations and log its hit at `now` in every
    /// policy it reserved; returns the request's completion number
    fn release(&mut self, permit: &Permit, now: Instant) -> u64 {
        self.completed = self.completed.saturating_add(1);
        let completion = self.completed;
        for name in &permit.reserved {
            if let Some(policy) = self.policies.get_mut(name) {
                policy.in_flight = policy.in_flight.saturating_sub(1);
                policy
                    .windows_mut()
                    .for_each(|window| window.log_own(now, completion));
            }
        }
        completion
    }

    fn end_discovery(&mut self, permit: &Permit, learned_policy: bool, now: Instant) {
        if !permit.discovery {
            return;
        }
        self.discovering = false;
        if !learned_policy {
            self.discovery_after = Some(later(now, self.config.discovery_backoff));
        }
    }
}

impl Policy {
    fn windows_mut(&mut self) -> impl Iterator<Item = &mut Window> {
        self.rules.iter_mut().flat_map(|rule| &mut rule.windows)
    }

    fn lock(&mut self, now: Instant, penalty: Duration) {
        if penalty.is_zero() {
            return;
        }
        self.locked_until = self.locked_until.max(Some(later(now, penalty)));
    }
}

/// The latest instant a request has to wait for, and why
#[derive(Default)]
struct Wait(Option<(Instant, WaitReason)>);

impl Wait {
    fn until(&mut self, until: Option<Instant>, now: Instant, reason: WaitReason) {
        let Some(until) = until.filter(|until| *until > now) else {
            return;
        };
        if self.0.is_none_or(|(current, _)| until > current) {
            self.0 = Some((until, reason));
        }
    }
}
