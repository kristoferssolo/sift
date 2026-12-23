//! Listing ages and the rate limit countdown, and when each next reads
//! differently
//!
//! Times are Unix seconds. The view shows them as of the UI's `now`, and the
//! shell wakes the UI only when a shown text is due to change, so nothing
//! ticks while nothing counts.

const MINUTE: u64 = 60;
const HOUR: u64 = 3600;
const DAY: u64 = 86_400;

/// Waits from here on read in minutes
const LONG_WAIT: u64 = 120;

/// How long ago `then` was, in whole minutes, hours or days
pub(in crate::tabs) fn age(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then);
    match (seconds / DAY, seconds / HOUR) {
        (0, 0) => format!("{} min ago", (seconds / MINUTE).max(1)),
        (0, hours) => format!("{hours} hr ago"),
        (1, _) => "1 day ago".to_owned(),
        (days, _) => format!("{days} days ago"),
    }
}

/// When the [`age`] of `then` next reads differently
fn age_changes(then: u64, now: u64) -> u64 {
    let seconds = now.saturating_sub(then);
    let (shown, unit) = match seconds {
        // The first two minutes both read "1 min ago"
        0..HOUR => ((seconds / MINUTE).max(1), MINUTE),
        HOUR..DAY => (seconds / HOUR, HOUR),
        _ => (seconds / DAY, DAY),
    };
    then.saturating_add(shown.saturating_add(1).saturating_mul(unit))
}

/// When any of the ages of `listed` next reads differently, at most once a
/// minute
///
/// Listings of the last hour each change at their own second. Letting an age
/// lag by up to a minute redraws them all together.
pub(in crate::tabs) fn ages_change(listed: impl Iterator<Item = u64>, now: u64) -> Option<u64> {
    listed
        .map(|then| age_changes(then, now))
        .min()
        .map(|at| at.max(now.saturating_add(MINUTE)))
}

/// The wait until `until` in seconds, or in minutes from two minutes on;
/// `None` once it is over
pub(super) fn wait(until: u64, now: u64) -> Option<String> {
    match until.saturating_sub(now) {
        0 => None,
        left @ 1..LONG_WAIT => Some(format!("{left} s")),
        left => Some(format!("{} min", left.div_ceil(MINUTE))),
    }
}

/// When the [`wait`] until `until` next reads differently
pub(super) fn wait_changes(until: u64, now: u64) -> Option<u64> {
    let left = match until.saturating_sub(now) {
        0 => return None,
        left @ 1..=LONG_WAIT => left.saturating_sub(1),
        // Down to the next whole minute
        left => left
            .saturating_sub(1)
            .checked_div(MINUTE)?
            .saturating_mul(MINUTE),
    };
    Some(until.saturating_sub(left))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_797_870_000;

    #[test]
    fn ages_round_down_to_the_largest_unit() {
        let ago = |seconds| age(NOW - seconds, NOW);
        assert_eq!(ago(0), "1 min ago");
        assert_eq!(ago(6 * 60 + 59), "6 min ago");
        assert_eq!(ago(3600), "1 hr ago");
        assert_eq!(ago(3 * 3600 + 1), "3 hr ago");
        assert_eq!(ago(86_400), "1 day ago");
        assert_eq!(ago(5 * 86_400), "5 days ago");
        assert_eq!(age(NOW + 5, NOW), "1 min ago", "listed ahead of the clock");
    }

    #[test]
    fn an_age_changes_exactly_when_its_text_does() {
        for seconds in [
            0, 30, 60, 119, 120, 3540, 3599, 3600, 9000, 86_399, 86_400, 200_000,
        ] {
            let then = NOW - seconds;
            let at = age_changes(then, NOW);
            assert!(at > NOW, "{seconds}");
            assert_eq!(age(then, at - 1), age(then, NOW), "{seconds}");
            assert_ne!(age(then, at), age(then, NOW), "{seconds}");
        }
    }

    #[test]
    fn many_ages_redraw_at_most_once_a_minute() {
        let minutes = (1..20).map(|n| NOW - n * 61);
        assert_eq!(ages_change(minutes, NOW), Some(NOW + 60));
        let old = [NOW - 90 * 60, NOW - 90_000];
        assert_eq!(ages_change(old.into_iter(), NOW), Some(NOW + 30 * 60));
        assert_eq!(ages_change([].into_iter(), NOW), None);
    }

    #[test]
    fn a_wait_changes_exactly_when_its_text_does() {
        for left in [1, 2, 60, 119, 120, 121, 150, 180, 181, 600] {
            let until = NOW + left;
            let at = wait_changes(until, NOW).unwrap();
            assert!(at > NOW, "{left}");
            assert_eq!(wait(until, at - 1), wait(until, NOW), "{left}");
            assert_ne!(wait(until, at), wait(until, NOW), "{left}");
        }
        assert_eq!(wait(NOW, NOW), None);
        assert_eq!(wait_changes(NOW, NOW), None, "a finished wait stops");
        assert_eq!(wait(NOW + 150, NOW).as_deref(), Some("3 min"));
    }
}
