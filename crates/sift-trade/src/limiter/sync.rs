//! Applying a response's rate-limit headers and 429s to the limiter
use std::time::{Duration, Instant};

use sift_game::Clock;

use crate::{
    headers::{Headers, RateLimitHeaders, retry_after},
    limiter::{
        RateLimiter, RuleWindows, Throttle, later,
        window::{Reporter, Window},
    },
};

/// Header Cloudflare sets on a challenge response
const CF_MITIGATED_HEADER: &str = "cf-mitigated";

impl<C: Clock> RateLimiter<C> {
    /// Replace the policy's buckets with the advertised ones and raise each
    /// count to the server's
    ///
    /// A bucket that keeps its period keeps its log. A bucket with a new
    /// period starts from the fullest old log of its rule, so a period change
    /// never forgets hits the state headers leave out. `own_hit` logs the
    /// completing request first when it reserved nothing in this policy.
    pub(super) fn sync_policy(
        &mut self,
        parsed: &RateLimitHeaders,
        now: Instant,
        reporter: Reporter,
        own_hit: bool,
    ) {
        let margin = self.config.margin;
        let policy = self.policies.entry(parsed.policy.clone()).or_default();
        let mut old_rules = std::mem::take(&mut policy.rules);
        policy.rules = parsed
            .rules
            .iter()
            .map(|rule| {
                let mut old = old_rules
                    .iter()
                    .position(|old| old.name == rule.name)
                    .map_or_else(Vec::new, |index| old_rules.swap_remove(index).windows);
                let fullest = old.iter().max_by_key(|window| window.count()).cloned();
                let mut windows: Vec<Window> = rule
                    .limits
                    .iter()
                    .map(|limit| {
                        old.iter()
                            .position(|window| window.limit().period == limit.period)
                            .map(|index| old.swap_remove(index))
                            .or_else(|| fullest.clone())
                            .map_or_else(
                                || Window::new(*limit),
                                |window| Window::with_limit(window, *limit),
                            )
                    })
                    .collect();
                for window in &mut windows {
                    window.prune(now, margin);
                    if own_hit {
                        window.log_own(now, reporter.completion);
                    }
                }
                for state in &rule.states {
                    if let Some(window) = windows
                        .iter_mut()
                        .find(|window| window.limit().period == state.period)
                    {
                        window.sync(state.hits, now, reporter);
                    }
                }
                RuleWindows {
                    name: rule.name.clone(),
                    windows,
                }
            })
            .collect();
        policy.lock(now, parsed.longest_active_restriction());
    }

    pub(super) fn throttle<H: Headers + ?Sized>(
        &mut self,
        parsed: Option<&RateLimitHeaders>,
        headers: &H,
        now: Instant,
    ) -> Throttle {
        let wait = retry_after(headers);
        let challenge = headers
            .header(CF_MITIGATED_HEADER)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("challenge"));
        match (parsed, wait) {
            (Some(parsed), _) => {
                let penalty = wait
                    .unwrap_or_default()
                    .max(parsed.longest_active_restriction())
                    .max(fallback_penalty(parsed));
                let policy = self.policies.entry(parsed.policy.clone()).or_default();
                policy.lock(now, penalty);
                Throttle::RateLimited {
                    until: policy.locked_until.unwrap_or(now),
                }
            }
            (None, Some(wait)) if !challenge => {
                let until = later(now, wait);
                self.host_locked_until = self.host_locked_until.max(Some(until));
                Throttle::EdgeBlock { until }
            }
            (None, _) => {
                self.challenged = true;
                Throttle::Challenge
            }
        }
    }
}

/// Penalty for a GGG 429 that states neither `Retry-After` nor an active
/// restriction: the restriction of the buckets the server reports as full,
/// or else the longest period, so the policy is never retried at once
fn fallback_penalty(parsed: &RateLimitHeaders) -> Duration {
    let full = parsed.rules.iter().flat_map(|rule| {
        rule.limits.iter().filter(|limit| {
            rule.states
                .iter()
                .filter(|state| state.period == limit.period)
                .any(|state| state.hits >= limit.max)
        })
    });
    let limits = || parsed.rules.iter().flat_map(|rule| &rule.limits);
    full.map(|limit| limit.restriction)
        .max()
        .filter(|penalty| !penalty.is_zero())
        .or_else(|| limits().map(|limit| limit.period).max())
        .unwrap_or_default()
        .max(Duration::from_secs(1))
}
