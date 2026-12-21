//! Sliding log of the hits one advertised bucket still counts
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::{headers::Limit, limiter::later};

/// One bucket with the hits it still counts, oldest first
///
/// A hit is logged when its response arrives, which is never earlier than
/// the server counted it, and counts for `period + margin`. The margin
/// covers the server's unknown window alignment. Requests still in flight
/// are counted by their policy and passed in, because they hold a slot in
/// every bucket however the buckets change.
#[derive(Clone, Debug)]
pub(super) struct Window {
    limit: Limit,
    log: VecDeque<Hit>,
}

/// One counted hit
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Hit {
    at: Instant,
    /// Completion number of our own request, or `None` for a hit only the
    /// server reported
    own: Option<u64>,
}

/// The request whose state headers are being applied, by completion number
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Reporter {
    /// Completions counted when it was sent: any later one may have reached
    /// the server after it, so its state headers may leave that one out
    pub(super) sent_after: u64,
    /// Its own completion number
    pub(super) completion: u64,
}

/// When a bucket can take one more request
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Slot {
    Free,
    At(Instant),
    /// Requests in flight hold the slots that would free up; only their
    /// completion frees one
    AfterCompletion,
}

impl Window {
    pub(super) const fn new(limit: Limit) -> Self {
        Self {
            limit,
            log: VecDeque::new(),
        }
    }

    /// Rebuild a window from restored hits, which need not be sorted
    pub(super) fn restored(limit: Limit, mut hits: Vec<Instant>) -> Self {
        hits.sort_unstable();
        Self {
            limit,
            log: hits.into_iter().map(|at| Hit { at, own: None }).collect(),
        }
    }

    pub(super) const fn limit(&self) -> Limit {
        self.limit
    }

    pub(super) fn hits(&self) -> impl Iterator<Item = Instant> + '_ {
        self.log.iter().map(|hit| hit.at)
    }

    /// Keep the hits of `old` under a new limit
    pub(super) fn with_limit(old: Self, limit: Limit) -> Self {
        Self {
            limit,
            log: old.log,
        }
    }

    const fn lifetime(&self, margin: Duration) -> Duration {
        self.limit.period.saturating_add(margin)
    }

    /// Drop hits that no longer count at `now`
    pub(super) fn prune(&mut self, now: Instant, margin: Duration) {
        let lifetime = self.lifetime(margin);
        while self
            .log
            .front()
            .is_some_and(|hit| now.saturating_duration_since(hit.at) >= lifetime)
        {
            self.log.pop_front();
        }
    }

    /// Number of completed hits counted at `now`, after [`Self::prune`]
    pub(super) fn count(&self) -> usize {
        self.log.len()
    }

    /// When one more request fits next to `in_flight` reserved ones
    ///
    /// Call [`Self::prune`] first.
    pub(super) fn next_free(&self, now: Instant, margin: Duration, in_flight: usize) -> Slot {
        let max = usize::try_from(self.limit.max).unwrap_or(usize::MAX);
        if max == 0 {
            // A zero-sized bucket never frees, so check back after a lifetime
            return Slot::At(later(now, self.lifetime(margin)));
        }
        let Some(excess) = self.count().saturating_add(in_flight).checked_sub(max) else {
            return Slot::Free;
        };
        // Freeing one slot needs the oldest `excess + 1` logged hits to expire
        self.log.get(excess).map_or(Slot::AfterCompletion, |hit| {
            Slot::At(later(hit.at, self.lifetime(margin)))
        })
    }

    /// Log our own request with completion number `completion` at `at`
    pub(super) fn log_own(&mut self, at: Instant, completion: u64) {
        self.record(Hit {
            at,
            own: Some(completion),
        });
    }

    /// Log a hit, keeping the log sorted by time
    fn record(&mut self, hit: Hit) {
        let index = self.log.partition_point(|logged| logged.at <= hit.at);
        self.log.insert(index, hit);
    }

    /// Make the newest hits count from `now`, as many as the server reports
    /// plus our own that it may not have seen when it answered `reporter`
    ///
    /// The server's count says how many hits it still holds, not which. Some
    /// may come from something else on the same address or account, such as
    /// the trade site in a browser, and be newer than our oldest entries, so
    /// matching counts prove nothing about when they expire. The newest hits
    /// are moved to `now` unless they are later already, and missing ones are
    /// added there; the log stays sorted.
    ///
    /// Responses can arrive out of order, so our requests that completed
    /// while `reporter` was in flight may have reached the server after it
    /// and be missing from its count; they are added to it. Requests still
    /// in flight are not subtracted: one may not have reached the server yet,
    /// so it cannot explain a reported hit. These rules may overcount but
    /// never undercount.
    pub(super) fn sync(&mut self, server_hits: u32, now: Instant, reporter: Reporter) {
        let unseen = self
            .log
            .iter()
            .filter(|hit| {
                hit.own
                    .is_some_and(|own| own > reporter.sent_after && own != reporter.completion)
            })
            .count();
        // One past the bucket's size already blocks it for a full lifetime;
        // the cap keeps a hostile header from making us allocate without limit
        let cap = usize::try_from(self.limit.max)
            .unwrap_or(usize::MAX)
            .saturating_add(1);
        let target = usize::try_from(server_hits)
            .unwrap_or(usize::MAX)
            .saturating_add(unseen)
            .min(cap);
        let newest: Vec<Hit> = self
            .log
            .drain(self.count().saturating_sub(target)..)
            .map(|hit| Hit {
                at: hit.at.max(now),
                ..hit
            })
            .collect();
        let missing = target.saturating_sub(newest.len());
        let padding = std::iter::repeat_n(Hit { at: now, own: None }, missing);
        for hit in newest.into_iter().chain(padding) {
            self.record(hit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: Duration = Duration::from_secs(1);
    /// A reporter sent after every logged completion
    const SAW_ALL: Reporter = Reporter {
        sent_after: u64::MAX,
        completion: u64::MAX,
    };

    fn window(max: u32, period: u64) -> Window {
        Window::new(Limit {
            max,
            period: Duration::from_secs(period),
            restriction: Duration::from_secs(60),
        })
    }

    #[test]
    fn a_full_window_frees_when_its_oldest_hit_expires() {
        let start = Instant::now();
        let mut window = window(2, 10);
        window.log_own(start, 0);
        assert_eq!(window.next_free(start, MARGIN, 0), Slot::Free);
        window.log_own(start + Duration::from_secs(3), 0);
        assert_eq!(
            window.next_free(start, MARGIN, 0),
            Slot::At(start + Duration::from_secs(11))
        );
        let later = start + Duration::from_secs(11);
        window.prune(later, MARGIN);
        assert_eq!(window.count(), 1);
        assert_eq!(window.next_free(later, MARGIN, 0), Slot::Free);
    }

    #[test]
    fn requests_in_flight_hold_their_slots_until_they_complete() {
        let start = Instant::now();
        let mut window = window(2, 10);
        assert_eq!(window.next_free(start, MARGIN, 2), Slot::AfterCompletion);
        window.log_own(start, 0);
        assert_eq!(
            window.next_free(start, MARGIN, 1),
            Slot::At(start + Duration::from_secs(11))
        );
    }

    #[test]
    fn syncing_pads_up_to_the_server_count_only() {
        let now = Instant::now();
        let mut window = window(3, 10);
        window.log_own(now, 0);
        window.sync(1, now, SAW_ALL);
        assert_eq!(window.count(), 1);
        window.sync(3, now, SAW_ALL);
        assert_eq!(window.count(), 3);
        window.sync(u32::MAX, now, SAW_ALL);
        assert_eq!(window.count(), 4);
    }

    #[test]
    fn syncing_moves_the_newest_hits_to_now() {
        let start = Instant::now();
        let now = start + Duration::from_secs(10);
        let mut window = window(3, 10);
        for at in [start, start + Duration::from_secs(4), now] {
            window.log_own(at, 0);
        }
        window.sync(2, now, SAW_ALL);
        let hits: Vec<_> = window.hits().collect();
        assert_eq!(hits, [start, now, now]);
    }

    #[test]
    fn completions_while_the_reporter_was_in_flight_add_to_its_count() {
        let now = Instant::now();
        let mut window = window(5, 10);
        // Completion 1 finished while completion 2 was in flight
        window.log_own(now, 1);
        window.log_own(now, 2);
        let reporter = Reporter {
            sent_after: 0,
            completion: 2,
        };
        window.sync(2, now, reporter);
        assert_eq!(window.count(), 3);
        window.sync(2, now, SAW_ALL);
        assert_eq!(window.count(), 3);
    }

    #[test]
    fn hits_stay_sorted_whatever_order_they_arrive_in() {
        let start = Instant::now();
        let mut window = Window::restored(
            window(5, 10).limit(),
            vec![start + Duration::from_secs(30), start],
        );
        window.log_own(start + Duration::from_secs(2), 0);
        let hits: Vec<_> = window.hits().collect();
        assert!(hits.is_sorted(), "{hits:?}");
    }

    #[test]
    fn a_zero_bucket_never_has_a_free_slot() {
        let now = Instant::now();
        let window = window(0, 10);
        assert_eq!(
            window.next_free(now, MARGIN, 0),
            Slot::At(now + Duration::from_secs(11))
        );
    }
}
