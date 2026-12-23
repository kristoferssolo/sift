//! Keeps the shown audit up to date and applies it

use std::{future::pending, sync::Arc};

use sift_filter::Document;
use sift_game::Game;
use tokio::{
    select,
    sync::{mpsc, watch},
};

use crate::{
    PerGame,
    audit::{
        Audit, AuditState, GameAudit, Notice, Request, Status,
        compare::{AuditPrices, Found, GRACE, Input, Known, Work},
        desk::{Asked, Desk, Wish},
        plan::Change,
    },
    filter_editor::{
        FilterAction, FilterRequest, OpenFilters, Requests, SavedFilter, TierChange, TierMoves,
        TierRequest,
    },
    pricing::WallClock,
    settings::Preferences,
};

/// Seconds between looks at the pricing service while it replaces stale
/// prices
const POLL: u64 = 3;
/// Looks before the audit gives up on fresh prices
const POLLS: u64 = GRACE / POLL;
/// Seconds between looks after that
const SLOW_POLL: u64 = 60;

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];

/// Compares the open filters with current prices
pub struct AuditService<P, W> {
    prices: Arc<P>,
    clock: W,
    filters: watch::Receiver<OpenFilters>,
    edits: Requests,
    state: watch::Sender<AuditState>,
    /// Tells whose prices to compare with
    preferences: watch::Receiver<Preferences>,
    desks: PerGame<Desk>,
    last_id: u64,
}

impl<P: AuditPrices, W: WallClock> AuditService<P, W> {
    /// An audit that reads `filters` from
    /// [`FilterEditor::open_filters`](crate::filter_editor::FilterEditor::open_filters),
    /// sends its moves to `edits` and publishes to `state`
    #[must_use]
    pub fn new(
        prices: P,
        clock: W,
        filters: watch::Receiver<OpenFilters>,
        edits: Requests,
        state: watch::Sender<AuditState>,
    ) -> Self {
        Self {
            prices: Arc::new(prices),
            clock,
            filters,
            edits,
            state,
            preferences: Preferences::unchanging(),
            desks: PerGame::default(),
            last_id: 0,
        }
    }

    /// Audit the game of `filter`, whose base types tell item classes
    #[must_use]
    pub fn with_filter(mut self, filter: &SavedFilter) -> Self {
        self.desks.get_mut(filter.game()).bases = Some(Arc::clone(filter.bases()));
        self
    }

    /// Use the league and currency of `preferences`, also after they change
    #[must_use]
    pub fn with_preferences(mut self, preferences: watch::Receiver<Preferences>) -> Self {
        self.preferences = preferences;
        self
    }

    /// Keep the audit of the game in `shown` up to date and run requests,
    /// until every sender is dropped
    ///
    /// While no audit shows, this asks for no prices and compares nothing.
    pub async fn serve(
        mut self,
        mut requests: mpsc::Receiver<Request>,
        mut shown: watch::Receiver<Option<Game>>,
    ) {
        for game in GAMES {
            self.follow(game);
        }
        let mut game = *shown.borrow_and_update();
        let mut work = game.and_then(|game| self.start(game, None));
        // When to look at the prices again
        let mut due = None;
        loop {
            select! {
                request = requests.recv() => {
                    let Some(request) = request else { return };
                    match self.run(request) {
                        Some(asked) if game == Some(asked) => {
                            due = None;
                            work = self.start(asked, work.take());
                        }
                        Some(hidden) => self.refuse(hidden),
                        None => {}
                    }
                }
                changed = shown.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if let Some(hidden) = game {
                        self.refuse(hidden);
                    }
                    game = *shown.borrow_and_update();
                    // Stops what is under way for the audit that showed
                    (due, work) = (None, None);
                    if let Some(game) = game {
                        self.desks.get_mut(game).polls = 0;
                        work = self.start(game, None);
                    }
                }
                changed = self.filters.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    // After a failure only the user asks for prices again
                    let compared = game.filter(|game| {
                        self.desks.get(*game).status != Status::Failed
                    });
                    self.take_answers(compared);
                    if let Some(game) = compared {
                        due = None;
                        work = self.start(game, work.take());
                    }
                }
                Ok(()) = self.preferences.changed() => {
                    for changed in GAMES {
                        let moved = self.follow(changed);
                        if moved && game == Some(changed) {
                            // Stops the request for the other league
                            drop(work.take());
                            due = None;
                            work = self.start(changed, None);
                        }
                    }
                }
                found = async {
                    match &mut work {
                        Some(work) => work.finish().await,
                        None => pending().await,
                    }
                } => {
                    if let Some(done) = work.take() {
                        due = self.take(done.game, found);
                    }
                }
                () = until(&self.clock, due) => {
                    due = None;
                    work = game.and_then(|game| self.start(game, work.take()));
                }
            }
        }
    }

    /// Take the league and currency in use for `game`; whether the league is
    /// another one or ended
    fn follow(&mut self, game: Game) -> bool {
        let chosen = Arc::clone(self.preferences.borrow_and_update().game(game));
        let desk = self.desks.get_mut(game);
        let moved = desk.follow(chosen);
        self.publish(game);
        moved
    }

    /// Compare the filter of `game` with its prices, on other threads,
    /// instead of what is `running`
    fn start(&mut self, game: Game, running: Option<Work>) -> Option<Work> {
        let now = self.clock.unix_now();
        // Not marked as seen, as the editor's answer comes the same way and
        // only `take_answers` reads it
        let document = self.document(game);
        let desk = self.desks.get_mut(game);
        let (Some(document), Some(bases)) = (document, desk.bases.clone()) else {
            desk.known = None;
            desk.status = Status::NoFilter;
            desk.busy = false;
            self.refuse(game);
            self.publish(game);
            return None;
        };
        if desk.chosen.league_ended {
            desk.known = None;
            desk.status = Status::LeagueEnded;
            desk.busy = false;
            self.refuse(game);
            self.publish(game);
            return None;
        }
        let league = desk.chosen.league.clone();
        let known = desk.known.clone().filter(|known| !known.is_old(now));
        let outdated =
            |known: &Known| !Arc::ptr_eq(&known.document, &document) || known.is_expired(now);
        desk.busy = desk.wish.is_some() || known.as_ref().is_some_and(outdated);
        if known.is_none() {
            desk.known = None;
            desk.status = Status::Loading;
        }
        self.publish(game);
        let input = Input {
            document,
            bases,
            known,
        };
        let start = |input| Work::start(Arc::clone(&self.prices), (game, league), input);
        Some(match running.filter(|work| work.game == game) {
            Some(work) => match work.replace(input) {
                Ok(()) => work,
                Err(input) => start(input),
            },
            None => start(input),
        })
    }

    /// Publish what a comparison found; when to look again
    fn take(&mut self, game: Game, found: Found) -> Option<u64> {
        let now = self.clock.unix_now();
        let current = self.is_current(game);
        let chosen = Arc::clone(self.preferences.borrow().game(game));
        let desk = self.desks.get_mut(game);
        // The settings may have changed at the same moment, and `follow` is
        // only next
        let same = matches!(found, Found::Same) && desk.is_for_league_of(&chosen);
        let wish = desk.wish.take();
        desk.busy = false;
        let due = match found {
            Found::NoPrices => {
                desk.known = None;
                desk.status = Status::Failed;
                None
            }
            Found::Stale(at) => {
                desk.polls = desk.polls.saturating_add(1);
                let given_up = desk.polls >= POLLS;
                if given_up || !current {
                    desk.known = None;
                    desk.status = if given_up {
                        Status::Stale(at)
                    } else {
                        Status::Loading
                    };
                }
                // What stays on screen is not to be applied
                desk.busy = desk.known.is_some();
                Some(now.saturating_add(if given_up { SLOW_POLL } else { POLL }))
            }
            Found::New(known) => {
                desk.status = Status::Ready(Arc::clone(&known.audit));
                desk.known = Some(known);
                None
            }
            Found::Same => None,
        };
        let due = due.or_else(|| {
            let fresh_until = desk.known.as_ref()?.fresh_until();
            desk.polls = 0;
            Some(fresh_until.max(now.saturating_add(POLL)))
        });
        if wish.is_some() {
            self.ask(game, wish.filter(|_| same));
        }
        self.publish(game);
        due
    }

    /// The open version of the filter of `game`
    fn document(&self, game: Game) -> Option<Arc<Document>> {
        let filters = self.filters.borrow();
        filters
            .get(game)
            .as_ref()
            .map(|open| Arc::clone(&open.document))
    }

    /// Whether the list of `game` is about the open version of its filter
    fn is_current(&self, game: Game) -> bool {
        let known = self.desks.get(game).known.as_ref();
        self.document(game)
            .zip(known)
            .is_some_and(|(open, known)| Arc::ptr_eq(&open, &known.document))
    }

    /// Do what the user asks; the game whose prices to look at now
    fn run(&mut self, request: Request) -> Option<Game> {
        let (game, wish) = match request {
            Request::Retry(game) => {
                self.prices.retry();
                let desk = self.desks.get_mut(game);
                desk.known = None;
                desk.told = None;
                desk.polls = 0;
                return Some(game);
            }
            Request::Apply {
                game,
                audit,
                kind,
                bases,
            } => (game, self.moves(game, &audit, kind, &bases)),
            Request::Undo(game) => (game, self.undoing(game)),
        };
        let desk = self.desks.get_mut(game);
        if desk.asked.is_some() || desk.wish.is_some() {
            // The first of two clicks is still on its way
            return None;
        }
        match wish {
            // The pricing service may have newer prices than the list
            Some(wish) if matches!(wish.change, TierChange::Move(_)) => {
                desk.wish = Some(wish);
                Some(game)
            }
            wish => {
                self.ask(game, wish);
                None
            }
        }
    }

    /// Send `wish` to the filter editor, or tell that it is outdated
    fn ask(&mut self, game: Game, wish: Option<Wish>) {
        let id = self.last_id.saturating_add(1);
        self.last_id = id;
        let asked = wish.and_then(|Wish { of, change, done }| {
            let action = FilterAction::Tiers(TierRequest { id, of, change });
            self.edits.push(FilterRequest { game, action }).ok()?;
            Some(Asked { id, done })
        });
        let open = self.document(game);
        let desk = self.desks.get_mut(game);
        desk.asked = asked;
        if asked.is_none() {
            desk.answer(Notice::Outdated, open);
            self.publish(game);
        }
    }

    /// Give up moves that still wait for the prices
    fn refuse(&mut self, game: Game) {
        if self.desks.get_mut(game).wish.take().is_some() {
            self.ask(game, None);
        }
    }

    /// The moves of the ticked `bases`, if `audit` is the current one and
    /// has them all
    fn moves(
        &self,
        game: Game,
        audit: &Arc<Audit>,
        kind: String,
        bases: &[String],
    ) -> Option<Wish> {
        let known = self.desks.get(game).known.as_ref()?;
        let current = Arc::ptr_eq(&known.audit, audit) && self.is_current(game);
        let category = audit.categories.iter().find(|c| c.kind == kind)?;
        let moves: Vec<_> = category
            .changes
            .iter()
            .filter(|change| bases.contains(&change.base))
            .map(Change::step)
            .collect();
        let count = moves.len();
        (current && count > 0 && count == bases.len()).then(|| Wish {
            of: Arc::clone(&known.document),
            change: TierChange::Move(TierMoves { kind, moves }),
            done: Notice::Applied(count),
        })
    }

    fn undoing(&self, game: Game) -> Option<Wish> {
        let open = self.filters.borrow().get(game).clone()?;
        let count = open.undo?.moves.len();
        Some(Wish {
            of: open.document,
            change: TierChange::Undo,
            done: Notice::Restored(count),
        })
    }

    /// Note what the filter editor did
    ///
    /// The `compared` game is about to be compared again, and its answer
    /// shows together with the new list.
    fn take_answers(&mut self, compared: Option<Game>) {
        for game in GAMES {
            let open = self.filters.borrow().get(game).clone();
            let answer = open.as_ref().and_then(|open| open.answer);
            let document = open.map(|open| open.document);
            let desk = self.desks.get_mut(game);
            match (desk.asked, answer) {
                (Some(asked), Some((id, done))) if asked.id == id => {
                    desk.asked = None;
                    let notice = if done { asked.done } else { Notice::Outdated };
                    desk.answer(notice, document);
                }
                // The file became unreadable, so no answer comes
                (Some(_), _) if document.is_none() => {
                    desk.asked = None;
                    desk.answer(Notice::Outdated, None);
                }
                _ => {
                    let document = document.as_ref().map(Arc::as_ptr);
                    desk.told = desk
                        .told
                        .take()
                        .filter(|told| told.of.as_ref().map(Arc::as_ptr) == document);
                }
            }
            if compared != Some(game) {
                self.publish(game);
            }
        }
    }

    fn publish(&self, game: Game) {
        let desk = self.desks.get(game);
        let filters = self.filters.borrow();
        let undo = filters
            .get(game)
            .as_ref()
            .and_then(|open| open.undo.as_ref());
        let audit = GameAudit {
            status: desk.status.clone(),
            currency: desk.chosen.currency,
            notice: desk.told.as_ref().map(|told| told.notice),
            undo: undo.cloned(),
            answered: desk.answered,
            busy: desk.busy || desk.asked.is_some(),
        };
        drop(filters);
        self.state.send_if_modified(|state| {
            let slot = state.get_mut(game);
            let changed = *slot != audit;
            if changed {
                *slot = audit;
            }
            changed
        });
    }
}

async fn until(clock: &impl WallClock, due: Option<u64>) {
    match due {
        Some(due) => clock.sleep_until(due).await,
        None => pending().await,
    }
}
