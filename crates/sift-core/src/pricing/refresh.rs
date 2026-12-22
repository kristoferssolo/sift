//! Scheduled refreshes of the pricing feeds on the app's Tokio runtime
//!
//! A [`Refresher`] keeps the feeds of each watched game and league fresh: the
//! league list, the poe.ninja price book and, with item names, the newest
//! Currency Exchange hour. One task runs a refresh cycle, then sleeps on the
//! [`WallClock`] until the earliest feed leaves its fresh window, a cooldown
//! ends or the next exchange hour starts. It never wakes in between, and
//! with nothing watched, or every feed held after a 4xx, it does not wake at
//! all until the watch list changes or [`Refresher::refresh_now`] is called.
//!
//! A cycle sends only what is due: fresh cached feeds cost a lookup, and
//! every request still goes through its host's rate limiter. Dropping the
//! refresher, or [`Refresher::shutdown`], cancels the task, which abandons a
//! request in flight, and stops the service's background revalidations.
use std::{collections::HashMap, pin::pin, sync::Arc};

use sift_game::{Game, LeagueId};
use sift_net::HttpTransport;
use tokio::{runtime::Handle, sync::watch, task::JoinHandle};

use crate::pricing::{PricingService, WallClock};

/// The shortest pause between cycles, so a due time in the past cannot spin
const MIN_PAUSE: u64 = 1;

/// The league whose prices to keep fresh, per game
#[derive(Clone, Debug, Default)]
struct Targets(HashMap<Game, LeagueId>);

impl Targets {
    /// Every target, in a fixed game order so requests are predictable
    fn iter(&self) -> impl Iterator<Item = (Game, &LeagueId)> {
        [Game::Poe1, Game::Poe2]
            .into_iter()
            .filter_map(|game| self.0.get(&game).map(|league| (game, league)))
    }
}

/// Handle of the background refresh task; dropping it stops the task
#[derive(Debug)]
pub struct Refresher {
    targets: watch::Sender<Targets>,
    closed: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Refresher {
    /// Keep the feeds of `game` and `league` fresh, replacing the league
    /// watched for `game` before
    pub fn watch(&self, game: Game, league: LeagueId) {
        self.targets
            .send_if_modified(|targets| targets.0.insert(game, league.clone()) != Some(league));
    }

    /// Stop refreshing the feeds of `game`
    pub fn unwatch(&self, game: Game) {
        self.targets
            .send_if_modified(|targets| targets.0.remove(&game).is_some());
    }

    /// Run a cycle now instead of at the next due time, such as after the
    /// system resumes or after [`PricingService::retry_rejected`]
    ///
    /// Fresh feeds are still served from the cache.
    pub fn refresh_now(&self) {
        self.targets.send_modify(|_| ());
    }

    /// Stop the task and wait until it has stopped
    pub async fn shutdown(mut self) {
        self.stop();
        // A cancelled task resolves with a cancellation error; either way it
        // has stopped
        let _ = (&mut self.task).await;
    }

    fn stop(&self) {
        self.closed.send_replace(true);
        self.task.abort();
    }
}

impl Drop for Refresher {
    fn drop(&mut self) {
        self.stop();
    }
}

impl<T: HttpTransport + 'static, W: WallClock> PricingService<T, W> {
    /// Start refreshing on `runtime`, the app's Tokio runtime, with nothing
    /// watched yet
    ///
    /// Run one refresher per service: stopping it also stops the service's
    /// background revalidations until the next start.
    #[must_use]
    pub fn start(self: &Arc<Self>, runtime: &Handle) -> Refresher {
        let (targets, receiver) = watch::channel(Targets::default());
        let closed = self.fetcher.closer();
        closed.send_replace(false);
        let task = runtime.spawn(run(Arc::clone(self), receiver));
        Refresher {
            targets,
            closed,
            task,
        }
    }
}

/// Refresh what is due, then sleep until the next due time or a change of
/// targets; return once the [`Refresher`] is gone
async fn run<T: HttpTransport + 'static, W: WallClock>(
    service: Arc<PricingService<T, W>>,
    mut targets: watch::Receiver<Targets>,
) {
    loop {
        let current = targets.borrow_and_update().clone();
        let mut cycle = pin!(renew_all(&service, &current));
        // A change during a cycle lets the cycle finish, so its requests are
        // not abandoned, and starts another one right after
        let mut changed = false;
        let due = loop {
            tokio::select! {
                due = &mut cycle => break due,
                result = targets.changed() => {
                    if result.is_err() {
                        return;
                    }
                    targets.mark_unchanged();
                    changed = true;
                }
            }
        };
        if changed {
            continue;
        }
        let wake = due.map(|due| due.max(service.fetcher.now().saturating_add(MIN_PAUSE)));
        tracing::debug!(wake, "pricing refresh cycle done");
        let sleep = async {
            match wake {
                Some(at) => service.fetcher.clock().sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = sleep => {}
            result = targets.changed() => {
                if result.is_err() {
                    return;
                }
            }
        }
    }
}

/// Renew every target's feeds in turn; the earliest due time of them all
async fn renew_all<T: HttpTransport + 'static, W: WallClock>(
    service: &PricingService<T, W>,
    targets: &Targets,
) -> Option<u64> {
    let mut due = None;
    for (game, league) in targets.iter() {
        due = earliest(due, service.renew(game, league).await);
    }
    due
}

/// The earlier of two optional due times
pub(super) fn earliest(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earliest_ignores_missing_due_times() {
        assert_eq!(earliest(None, None), None);
        assert_eq!(earliest(Some(5), None), Some(5));
        assert_eq!(earliest(None, Some(7)), Some(7));
        assert_eq!(earliest(Some(9), Some(3)), Some(3));
    }

    #[test]
    fn targets_iterate_in_game_order() {
        let mut targets = Targets::default();
        targets.0.insert(Game::Poe2, LeagueId("Dawn".to_owned()));
        targets.0.insert(Game::Poe1, LeagueId("Covens".to_owned()));
        let games: Vec<_> = targets.iter().map(|(game, _)| game).collect();
        assert_eq!(games, [Game::Poe1, Game::Poe2]);
    }
}
