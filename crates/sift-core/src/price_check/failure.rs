//! Why a price check has no listings, in terms a view can show calmly

use std::time::{Duration, Instant};

use sift_net::TradeError;
use sift_trade::Throttle;

/// A trade failure reduced to what the user can act on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The rate limit holds requests for about `retry_in`, as of the failure
    RateLimited { retry_in: Duration },
    /// The trade site asks for a browser challenge; waiting never helps
    Challenged,
    /// Other requests held the limiter for too long or cancelled this one
    Busy,
    /// No response arrived
    Unreachable,
    /// The trade site refused the search or answered with an error
    Rejected,
}

impl Failure {
    /// The failure of `error` as of `now`
    ///
    /// A cancelled check counts as [`Self::Busy`]: usually a newer check has
    /// replaced its card and nobody sees it, but a card that is still the
    /// newest must not load forever.
    #[must_use]
    pub fn of(error: &TradeError, now: Instant) -> Self {
        let retry_in = |until: Instant| Self::RateLimited {
            retry_in: until.saturating_duration_since(now),
        };
        match error {
            TradeError::RateLimited { until, .. }
            | TradeError::Throttled(
                Throttle::RateLimited { until } | Throttle::EdgeBlock { until },
            ) => retry_in(*until),
            TradeError::Challenged | TradeError::Throttled(Throttle::Challenge) => Self::Challenged,
            TradeError::Busy | TradeError::Cancelled => Self::Busy,
            TradeError::Transport(_) => Self::Unreachable,
            TradeError::Query(_) | TradeError::Response(_) => Self::Rejected,
        }
    }
}

#[cfg(test)]
mod tests {
    use sift_trade::WaitReason;

    use super::*;

    #[test]
    fn rate_limits_report_the_remaining_wait() {
        let now = Instant::now();
        let until = now + Duration::from_secs(42);
        let limited = TradeError::RateLimited {
            until,
            reason: WaitReason::Penalty,
        };
        let expected = Failure::RateLimited {
            retry_in: Duration::from_secs(42),
        };
        assert_eq!(Failure::of(&limited, now), expected);
        let throttled = TradeError::Throttled(Throttle::EdgeBlock { until });
        assert_eq!(Failure::of(&throttled, now), expected);
        let passed = Failure::of(&limited, until + Duration::from_secs(1));
        assert_eq!(
            passed,
            Failure::RateLimited {
                retry_in: Duration::ZERO
            }
        );
    }

    #[test]
    fn challenges_and_cancellations_are_reported() {
        let now = Instant::now();
        let challenge = TradeError::Throttled(Throttle::Challenge);
        assert_eq!(Failure::of(&challenge, now), Failure::Challenged);
        assert_eq!(Failure::of(&TradeError::Cancelled, now), Failure::Busy);
        assert_eq!(Failure::of(&TradeError::Busy, now), Failure::Busy);
    }
}
