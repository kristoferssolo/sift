//! Per cache key state of the fetcher: parsed values, refresh locks and
//! cooldowns
//!
//! Every write prunes what can no longer matter, so a long-running service
//! holds only live keys: values past their cache lifetime, cooldowns in the
//! past and refresh locks nobody holds. Currency Exchange keys name an hour,
//! so without pruning each hour would stay in memory for good. Holds stay
//! until a refresh of their key succeeds or the user retries, so they are
//! bounded by the 4xx responses since then.
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

pub(super) type Flight = Arc<tokio::sync::Mutex<()>>;

/// A parsed value kept in memory
struct Memo {
    fetched_at: u64,
    expires_at: u64,
    value: Arc<dyn Any + Send + Sync>,
}

#[derive(Default)]
pub(super) struct Keys {
    memo: Mutex<HashMap<String, Memo>>,
    flights: Mutex<HashMap<String, Flight>>,
    cooldowns: Mutex<HashMap<String, u64>>,
    /// When the refresher may try a key again after a failure
    deferrals: Mutex<HashMap<String, u64>>,
    /// Keys whose last refresh answered 4xx: no background refresh until
    /// released
    held: Mutex<HashSet<String>>,
}

impl Keys {
    /// The value of `key` and when it was fetched
    pub(super) fn value(&self, key: &str) -> Option<(u64, Arc<dyn Any + Send + Sync>)> {
        lock(&self.memo)
            .get(key)
            .map(|memo| (memo.fetched_at, Arc::clone(&memo.value)))
    }

    /// Keep `value` until `expires_at`, dropping expired values and
    /// releasing a hold on `key`
    pub(super) fn remember(
        &self,
        key: &str,
        fetched_at: u64,
        expires_at: u64,
        value: Arc<dyn Any + Send + Sync>,
        now: u64,
    ) {
        let mut memo = lock(&self.memo);
        memo.retain(|_, memo| memo.expires_at > now);
        memo.insert(
            key.to_owned(),
            Memo {
                fetched_at,
                expires_at,
                value,
            },
        );
        drop(memo);
        lock(&self.held).remove(key);
    }

    /// Stop background and scheduled refreshes of `key` after a 4xx
    pub(super) fn hold(&self, key: &str) {
        lock(&self.held).insert(key.to_owned());
    }

    pub(super) fn is_held(&self, key: &str) -> bool {
        lock(&self.held).contains(key)
    }

    /// Allow background and scheduled refreshes of every held key again
    pub(super) fn release_all(&self) {
        lock(&self.held).clear();
    }

    /// The refresh lock of `key`, dropping idle locks of other keys
    ///
    /// A lock only the map refers to has no holder or waiter, so dropping it
    /// is safe; the next refresh of its key creates a new one. Pruning here,
    /// where locks are created, bounds the map even when no fetch succeeds.
    pub(super) fn flight(&self, key: &str) -> Flight {
        let mut flights = lock(&self.flights);
        flights.retain(|_, flight| Arc::strong_count(flight) > 1);
        Arc::clone(flights.entry(key.to_owned()).or_default())
    }

    /// Until when `key` cools down, if it still does at `now`
    pub(super) fn cooling(&self, key: &str, now: u64) -> Option<u64> {
        pending(&self.cooldowns, key, now)
    }

    /// Hold back requests for `key` until `until`, dropping past cooldowns
    pub(super) fn cool(&self, key: &str, until: u64, now: u64) {
        set(&self.cooldowns, key, until, now);
    }

    /// Until when the refresher leaves `key` alone, if it still does at `now`
    pub(super) fn deferred(&self, key: &str, now: u64) -> Option<u64> {
        pending(&self.deferrals, key, now)
    }

    /// Keep the refresher from trying `key` again before `until`, dropping
    /// past deferrals; reads the user starts are not affected
    pub(super) fn defer(&self, key: &str, until: u64, now: u64) {
        set(&self.deferrals, key, until, now);
    }
}

/// The deadline of `key` in `deadlines`, if it is still ahead at `now`
fn pending(deadlines: &Mutex<HashMap<String, u64>>, key: &str, now: u64) -> Option<u64> {
    lock(deadlines)
        .get(key)
        .copied()
        .filter(|until| *until > now)
}

/// Set the deadline of `key`, dropping deadlines already past at `now`
fn set(deadlines: &Mutex<HashMap<String, u64>>, key: &str, until: u64, now: u64) {
    let mut deadlines = lock(deadlines);
    deadlines.retain(|_, until| *until > now);
    deadlines.insert(key.to_owned(), until);
}

fn lock<V>(mutex: &Mutex<V>) -> MutexGuard<'_, V> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3600;

    #[test]
    fn expired_values_cooldowns_and_idle_locks_are_released() {
        let keys = Keys::default();
        // A day of hourly keys, each kept for two hours
        for hour in 0..24 {
            let now = hour * HOUR;
            let key = format!("exchange:poe1:{now}");
            let _held = keys.flight(&key);
            keys.cool(&key, now + 60, now);
            keys.remember(&key, now, now + 2 * HOUR, Arc::new(hour), now);
        }
        assert_eq!(lock(&keys.memo).len(), 2);
        assert_eq!(lock(&keys.cooldowns).len(), 1);
        // Only the last key's lock was in use when the next one was created
        assert_eq!(lock(&keys.flights).len(), 1);
        assert!(keys.value("exchange:poe1:0").is_none());
        assert_eq!(
            keys.value(&format!("exchange:poe1:{}", 23 * HOUR))
                .map(|(at, _)| at),
            Some(23 * HOUR)
        );
    }

    #[test]
    fn idle_locks_are_released_even_when_nothing_is_remembered() {
        let keys = Keys::default();
        // An outage: every hourly attempt fails, so nothing is remembered
        for hour in 0..24 {
            let flight = keys.flight(&format!("exchange:poe1:{}", hour * HOUR));
            drop(flight.try_lock().unwrap());
        }
        assert_eq!(lock(&keys.flights).len(), 1);
    }

    #[test]
    fn a_held_lock_survives_pruning() {
        let keys = Keys::default();
        let flight = keys.flight("a");
        let guard = flight.try_lock().unwrap();
        let _other = keys.flight("b");
        assert!(keys.flight("a").try_lock().is_err());
        drop(guard);
    }

    #[test]
    fn holds_last_until_released_or_replaced() {
        let keys = Keys::default();
        keys.remember("a", 0, 10, Arc::new(1), 0);
        keys.hold("a");
        // A key without a value can be held too, so a 4xx on the first
        // request stops scheduled refreshes as well
        keys.hold("missing");
        assert!(keys.is_held("a"));
        assert!(keys.is_held("missing"));
        keys.release_all();
        assert!(!keys.is_held("a"));
        assert!(!keys.is_held("missing"));
        keys.hold("a");
        keys.remember("a", 5, 15, Arc::new(2), 5);
        assert!(!keys.is_held("a"));
    }
}
