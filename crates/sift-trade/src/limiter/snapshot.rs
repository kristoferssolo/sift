//! Versioned export and restore of penalty state across restarts
//!
//! Restarting must not forget a penalty or the hits that count towards one,
//! or the next session would trip the limit again and earn a longer
//! restriction. Instants do not survive a restart, so the snapshot stores
//! wall-clock Unix milliseconds that the caller anchors with the current
//! [`SystemTime`].

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sift_game::Clock;

use crate::{
    error::RestoreError,
    headers::Limit,
    limiter::{Endpoint, Policy, RateLimiter, RuleWindows, later, window::Window},
};

/// The snapshot format this build writes and reads
pub const SNAPSHOT_VERSION: u32 = 1;

/// Penalty state of one host's limiter
///
/// A Cloudflare challenge is not part of it: after a restart the next
/// request finds out again whether it still applies.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PenaltySnapshot {
    pub version: u32,
    /// Unix milliseconds until which an edge block locks the host
    pub host_locked_until: Option<u64>,
    /// Endpoint name to policy name
    pub endpoints: Vec<(String, String)>,
    pub policies: Vec<PolicySnapshot>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PolicySnapshot {
    pub name: String,
    /// Unix milliseconds until which the policy is restricted
    pub locked_until: Option<u64>,
    pub rules: Vec<RuleSnapshot>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuleSnapshot {
    pub name: String,
    pub windows: Vec<WindowSnapshot>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub max: u32,
    pub period_secs: u64,
    pub restriction_secs: u64,
    /// Unix milliseconds of each hit that still counts
    pub hits: Vec<u64>,
}

/// Converts between this process's instants and wall-clock Unix milliseconds
struct Anchor {
    now: Instant,
    wall_ms: u64,
}

impl Anchor {
    fn new(now: Instant, wall: SystemTime) -> Self {
        let wall_ms = wall.duration_since(UNIX_EPOCH).map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
        Self { now, wall_ms }
    }

    fn to_wall(&self, at: Instant) -> u64 {
        at.checked_duration_since(self.now).map_or_else(
            || {
                self.wall_ms
                    .saturating_sub(millis(self.now.saturating_duration_since(at)))
            },
            |ahead| self.wall_ms.saturating_add(millis(ahead)),
        )
    }

    /// `None` when the instant lies before this process's clock can express
    fn to_instant(&self, wall_ms: u64) -> Option<Instant> {
        wall_ms.checked_sub(self.wall_ms).map_or_else(
            || {
                let behind = self.wall_ms.saturating_sub(wall_ms);
                self.now.checked_sub(Duration::from_millis(behind))
            },
            |ahead| Some(later(self.now, Duration::from_millis(ahead))),
        )
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

impl<C: Clock> RateLimiter<C> {
    /// Export the penalty state, with `wall` as the current wall-clock time
    #[must_use]
    pub fn export(&self, wall: SystemTime) -> PenaltySnapshot {
        let anchor = Anchor::new(self.clock.now(), wall);
        let mut endpoints: Vec<_> = self
            .endpoints
            .iter()
            .map(|(endpoint, policy)| (endpoint.as_str().to_owned(), policy.clone()))
            .collect();
        endpoints.sort_unstable();
        let mut policies: Vec<_> = self
            .policies
            .iter()
            .map(|(name, policy)| PolicySnapshot {
                name: name.clone(),
                locked_until: policy.locked_until.map(|until| anchor.to_wall(until)),
                rules: policy
                    .rules
                    .iter()
                    .map(|rule| RuleSnapshot {
                        name: rule.name.clone(),
                        windows: rule
                            .windows
                            .iter()
                            .map(|window| export_window(window, &anchor, policy.in_flight))
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        policies.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        PenaltySnapshot {
            version: SNAPSHOT_VERSION,
            host_locked_until: self.host_locked_until.map(|until| anchor.to_wall(until)),
            endpoints,
            policies,
        }
    }

    /// Replace the limiter's penalty state with a snapshot, with `wall` as the
    /// current wall-clock time
    ///
    /// Expired locks and hits are dropped. Endpoints keep their policy, so
    /// they need no discovery request after a restart.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreError::UnsupportedVersion`] for a snapshot written by
    /// another format version, leaving the limiter unchanged.
    pub fn restore(
        &mut self,
        snapshot: &PenaltySnapshot,
        wall: SystemTime,
    ) -> Result<(), RestoreError> {
        if snapshot.version != SNAPSHOT_VERSION {
            return Err(RestoreError::UnsupportedVersion {
                found: snapshot.version,
                supported: SNAPSHOT_VERSION,
            });
        }
        let now = self.clock.now();
        let anchor = Anchor::new(now, wall);
        let pending = |until: Option<u64>| {
            until
                .and_then(|until| anchor.to_instant(until))
                .filter(|until| *until > now)
        };
        self.host_locked_until = pending(snapshot.host_locked_until);
        // An endpoint whose policy is missing would otherwise send unlimited
        self.endpoints = snapshot
            .endpoints
            .iter()
            .filter(|(_, policy)| snapshot.policies.iter().any(|known| known.name == *policy))
            .map(|(endpoint, policy)| (Endpoint::from(endpoint.clone()), policy.clone()))
            .collect();
        let margin = self.config.margin;
        self.policies = snapshot
            .policies
            .iter()
            .map(|policy| {
                let rules = policy
                    .rules
                    .iter()
                    .map(|rule| RuleWindows {
                        name: rule.name.clone(),
                        windows: rule
                            .windows
                            .iter()
                            .map(|window| restore_window(window, &anchor, now, margin))
                            .collect(),
                    })
                    .collect();
                let restored = Policy {
                    rules,
                    locked_until: pending(policy.locked_until),
                    in_flight: 0,
                };
                (policy.name.clone(), restored)
            })
            .collect();
        self.discovering = false;
        self.discovery_after = None;
        Ok(())
    }
}

/// Requests in flight are exported as hits at the anchor's instant: they
/// cannot complete in the next process, but the server may count them
fn export_window(window: &Window, anchor: &Anchor, in_flight: usize) -> WindowSnapshot {
    let limit = window.limit();
    let pending = std::iter::repeat_n(anchor.wall_ms, in_flight);
    WindowSnapshot {
        max: limit.max,
        period_secs: limit.period.as_secs(),
        restriction_secs: limit.restriction.as_secs(),
        hits: window
            .hits()
            .map(|hit| anchor.to_wall(hit))
            .chain(pending)
            .collect(),
    }
}

fn restore_window(
    snapshot: &WindowSnapshot,
    anchor: &Anchor,
    now: Instant,
    margin: Duration,
) -> Window {
    let limit = Limit {
        max: snapshot.max,
        period: Duration::from_secs(snapshot.period_secs),
        restriction: Duration::from_secs(snapshot.restriction_secs),
    };
    // A hit too old for this process's clock has expired long ago
    let hits = snapshot
        .hits
        .iter()
        .filter_map(|hit| anchor.to_instant(*hit))
        .collect();
    let mut window = Window::restored(limit, hits);
    window.prune(now, margin);
    window
}
