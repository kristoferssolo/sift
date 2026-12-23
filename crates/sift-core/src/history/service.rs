//! The service: stores checks one after the other and publishes the lists

use std::collections::HashSet;

use sift_game::{Game, LeagueId};
use sift_store::{Error, History, State};
use tokio::sync::{mpsc, watch};

use crate::{
    UnixClock,
    history::{
        CheckedItem, Checks, EntryId, Event, Events, HistoryState, LIMIT, PastCheck, Problem,
        Request,
        stored::{game_key, past_check, price_record, record, reopen, seconds},
    },
    price_check::{self, CheckId, ShownPrice},
};

/// Records price checks and opens them again
pub struct HistoryService {
    state: watch::Sender<HistoryState>,
    store: History,
    /// Read by the price checker, which shows the items the user opens
    prices: mpsc::Sender<price_check::Request>,
    clock: UnixClock,
    /// The newest check, the only one that can still get a price
    newest: Option<Newest>,
    /// Entries whose item this version cannot parse
    unreadable: HashSet<EntryId>,
}

struct Newest {
    check: CheckId,
    item: Box<CheckedItem>,
    row: Row,
}

/// The newest check's place in the database
#[derive(Clone, Copy)]
enum Row {
    /// It could not be stored; the next price tries again
    Missing,
    /// It shows an older check again, which its first price replaces
    Reopened(EntryId),
    Own(EntryId),
}

impl Row {
    const fn entry(self) -> Option<EntryId> {
        match self {
            Self::Missing => None,
            Self::Reopened(entry) | Self::Own(entry) => Some(entry),
        }
    }
}

impl HistoryService {
    /// A service that publishes to `state`, keeps checks in `store` and
    /// opens them through `prices`
    #[must_use]
    pub fn new(
        state: watch::Sender<HistoryState>,
        store: &State,
        prices: mpsc::Sender<price_check::Request>,
        clock: UnixClock,
    ) -> Self {
        Self {
            state,
            store: store.history(),
            prices,
            clock,
            newest: None,
            unreadable: HashSet::new(),
        }
    }

    /// Record `events` and answer `requests` until the senders of `requests`
    /// are gone
    ///
    /// What was recorded by then is still stored, so an app that waits for
    /// this before it quits loses no check. Nothing runs in between.
    pub async fn serve(
        mut self,
        Events(mut events): Events,
        mut requests: mpsc::Receiver<Request>,
    ) {
        self.refresh(&[Game::Poe1, Game::Poe2]).await;
        loop {
            tokio::select! {
                Some(event) = events.recv() => self.take(event).await,
                request = requests.recv() => match request {
                    Some(Request::Refresh) => {
                        self.clear(Problem::NotOpened);
                        self.refresh(&[Game::Poe1, Game::Poe2]).await;
                    }
                    Some(Request::Open { entry, over }) => self.open(entry, over).await,
                    None => break,
                },
            }
        }
        while let Ok(event) = events.try_recv() {
            self.take(event).await;
        }
    }

    async fn take(&mut self, event: Event) {
        match event {
            Event::Checked { check, item, entry } => self.checked(check, item, entry).await,
            Event::Priced {
                check,
                league,
                price,
                at,
            } => self.priced(check, league, &price, at).await,
            Event::Unreadable(entry) => {
                tracing::warn!("this version cannot read the item of a past price check");
                self.unreadable.insert(entry);
                self.fail(Problem::NotOpened);
                self.refresh(&[Game::Poe1, Game::Poe2]).await;
            }
            Event::NotReopened => self.fail(Problem::NotOpened),
        }
    }

    async fn checked(&mut self, check: CheckId, item: Box<CheckedItem>, entry: Option<EntryId>) {
        let game = item.game;
        let row = match entry {
            Some(entry) => {
                self.clear(Problem::NotOpened);
                Row::Reopened(entry)
            }
            None => self.add(&item, None).await,
        };
        self.newest = Some(Newest { check, item, row });
        self.refresh(&[game]).await;
    }

    async fn priced(&mut self, check: CheckId, league: LeagueId, price: &ShownPrice, at: u64) {
        let Some(mut newest) = self.newest.take_if(|newest| newest.check == check) else {
            return;
        };
        if newest.item.league != league {
            // The older price stays true for its own league
            newest.item.league = league;
            newest.row = Row::Missing;
        }
        let row = match newest.row {
            Row::Own(entry) => self.set_price(entry, &newest.item, price, at).await,
            Row::Missing | Row::Reopened(_) => {
                match self.add(&newest.item, Some((price, at))).await {
                    Row::Missing => newest.row,
                    row => row,
                }
            }
        };
        let game = newest.item.game;
        self.newest = Some(Newest { row, ..newest });
        self.refresh(&[game]).await;
    }

    async fn set_price(
        &self,
        entry: EntryId,
        item: &CheckedItem,
        price: &ShownPrice,
        at: u64,
    ) -> Row {
        let stored = self
            .store
            .set_price(entry.0, &price_record(price), seconds(at))
            .await;
        match self.saved(stored) {
            Some(false) => self.add(item, Some((price, at))).await,
            Some(true) | None => Row::Own(entry),
        }
    }

    async fn add(&self, item: &CheckedItem, price: Option<(&ShownPrice, u64)>) -> Row {
        let stored = self.store.add(&record(item, price), LIMIT).await;
        self.saved(stored)
            .map_or(Row::Missing, |id| Row::Own(EntryId(id)))
    }

    /// The result of a write, whose failure the state names until one works
    fn saved<T>(&self, stored: Result<T, Error>) -> Option<T> {
        match stored {
            Ok(value) => {
                self.clear(Problem::NotSaved);
                Some(value)
            }
            Err(error) => {
                tracing::warn!(%error, "could not record a price check");
                self.fail(Problem::NotSaved);
                None
            }
        }
    }

    async fn open(&self, entry: EntryId, over: Option<CheckId>) {
        let stored = self.store.get(entry.0).await;
        let stored = stored
            .inspect_err(|error| tracing::warn!(%error, "could not read a past price check"))
            .ok()
            .flatten();
        let sent = stored
            .and_then(|record| reopen(entry, record, over))
            .map(price_check::Request::Reopen)
            .is_some_and(|request| self.prices.try_send(request).is_ok());
        if !sent {
            self.fail(Problem::NotOpened);
        }
    }

    fn fail(&self, problem: Problem) {
        self.state.send_if_modified(|state| {
            let changed = state.problem != Some(problem);
            state.problem = Some(problem);
            changed
        });
    }

    fn clear(&self, problem: Problem) {
        self.state
            .send_if_modified(|state| state.problem.take_if(|it| *it == problem).is_some());
    }

    /// Publish the stored checks of `games`
    ///
    /// A list read earlier stays when the store cannot be read now.
    async fn refresh(&self, games: &[Game]) {
        let mut lists = Vec::new();
        for &game in games {
            lists.push((game, self.list(game).await));
        }
        let offset = self.store.utc_offset(seconds(self.clock.now())).await;
        let newest = self.newest.as_ref();
        let current = newest.and_then(|newest| Some((newest.check, newest.row.entry()?)));
        self.state.send_if_modified(|state| {
            let mut next = state.clone();
            for (game, list) in lists {
                match (list, next.checks(game)) {
                    (Some(checks), _) => next.set_checks(game, Checks::Ready(checks.into())),
                    (None, Checks::Loading) => next.set_checks(game, Checks::Failed),
                    (None, Checks::Ready(_) | Checks::Failed) => {}
                }
            }
            next.utc_offset = offset.unwrap_or(next.utc_offset);
            next.current = current;
            let changed = *state != next;
            *state = next;
            changed
        });
    }

    /// The checks of `game` that can be read
    async fn list(&self, game: Game) -> Option<Vec<PastCheck>> {
        let rows = self.store.list(game_key(game)).await;
        let rows = rows
            .inspect_err(|error| tracing::warn!(%error, "could not read the past price checks"))
            .ok()?;
        let stored = rows.len();
        let checks: Vec<_> = rows
            .into_iter()
            .filter_map(Result::ok)
            .filter_map(|row| {
                let unreadable = self.unreadable.contains(&EntryId(row.id));
                past_check(row, unreadable)
            })
            .collect();
        match stored.saturating_sub(checks.len()) {
            0 => {}
            damaged => tracing::warn!(damaged, "left out past price checks that are damaged"),
        }
        Some(checks)
    }
}
