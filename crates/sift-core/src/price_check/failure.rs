//! Why a price check has no listings, in terms a view can show calmly

use std::time::Instant;

use sift_net::TradeError;
use sift_trade::Throttle;

/// A trade failure reduced to what the user can act on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The rate limit holds requests until this Unix second
    RateLimited { until: u64 },
    /// The trade site asks for a browser challenge; waiting never helps
    Challenged,
    /// Other requests held the limiter for too long or cancelled this one
    Busy,
    /// No response arrived
    Unreachable,
    /// The trade site refused the search or answered with an error
    Rejected,
    /// The chosen league is over, so nothing was asked for
    LeagueEnded,
}

impl Failure {
    /// The Unix second from which trying again can succeed, for failures
    /// that name one
    #[must_use]
    pub const fn retry_at(self) -> Option<u64> {
        match self {
            Self::RateLimited { until } => Some(until),
            Self::Challenged
            | Self::Busy
            | Self::Unreachable
            | Self::Rejected
            | Self::LeagueEnded => None,
        }
    }

    /// The failure of `error` at `now`, which is the Unix second `unix_now`
    ///
    /// A cancelled check counts as [`Self::Busy`]: usually a newer check has
    /// replaced its card and nobody sees it, but a card that is still the
    /// newest must not load forever.
    #[must_use]
    pub fn of(error: &TradeError, now: Instant, unix_now: u64) -> Self {
        let limited = |until: Instant| {
            let wait = until.saturating_duration_since(now);
            // Rounded up, so the wait is over once the clock reads `until`
            let seconds = wait
                .as_secs()
                .saturating_add(u64::from(wait.subsec_nanos() > 0));
            Self::RateLimited {
                until: unix_now.saturating_add(seconds),
            }
        };
        match error {
            TradeError::RateLimited { until, .. }
            | TradeError::Throttled(
                Throttle::RateLimited { until } | Throttle::EdgeBlock { until },
            ) => limited(*until),
            TradeError::Challenged | TradeError::Throttled(Throttle::Challenge) => Self::Challenged,
            TradeError::Busy | TradeError::Cancelled => Self::Busy,
            TradeError::Transport(_) => Self::Unreachable,
            TradeError::Query(_) | TradeError::Response(_) => Self::Rejected,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sift_trade::WaitReason;

    use super::*;

    const NOW: u64 = 1_797_870_000;

    #[test]
    fn rate_limits_report_when_the_wait_ends() {
        let now = Instant::now();
        let until = now + Duration::from_millis(41_200);
        let limited = TradeError::RateLimited {
            until,
            reason: WaitReason::Penalty,
        };
        let expected = Failure::RateLimited { until: NOW + 42 };
        assert_eq!(Failure::of(&limited, now, NOW), expected);
        let throttled = TradeError::Throttled(Throttle::EdgeBlock { until });
        assert_eq!(Failure::of(&throttled, now, NOW), expected);
        let passed = Failure::of(&limited, until + Duration::from_secs(1), NOW);
        assert_eq!(passed, Failure::RateLimited { until: NOW });
    }

    #[test]
    fn challenges_and_cancellations_are_reported() {
        let of = |error| Failure::of(&error, Instant::now(), NOW);
        assert_eq!(
            of(TradeError::Throttled(Throttle::Challenge)),
            Failure::Challenged
        );
        assert_eq!(of(TradeError::Cancelled), Failure::Busy);
        assert_eq!(of(TradeError::Busy), Failure::Busy);
    }
}
