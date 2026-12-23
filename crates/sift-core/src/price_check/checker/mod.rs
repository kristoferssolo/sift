//! The checker: runs searches and fetches and publishes what they find

mod estimate;
mod paging;

use std::{
    future::{Future, pending},
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use sift_game::{Clock as _, Game, LeagueId};
use sift_net::{HttpTransport, TokioClock, TradeClient, TradeError};
use sift_trade::TradeQuery;
use tokio::sync::{mpsc, watch};

use crate::{
    history::{EntryId, Event, Recorder},
    price_check::{
        CheckError, CheckId, Failure, GameData, ItemCard, PriceBooks, PriceCheck, PriceCheckState,
        Prices, Reopen, Reopened, Request, Results, SearchId, SearchTerms, ShownPrice,
        checker::{estimate::Unpriced, paging::Page},
    },
    pricing::{SystemWallClock, WallClock},
    settings::{GamePreferences, Preferences},
};

type Running<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// What a request started
struct Started<'a> {
    /// Finds listings, instead of the requests before it
    listings: Running<'a>,
    /// The estimate that the check still needs
    unpriced: Option<Unpriced>,
}

/// One game's data and trade client
struct Engine<T> {
    data: GameData,
    client: TradeClient<T>,
}

/// What the history knows about an item it reopens
struct Earlier {
    entry: EntryId,
    league: LeagueId,
    reopened: Reopened,
}

/// Runs price checks and publishes their state
pub struct PriceChecker<T, W = SystemWallClock, B = ()> {
    engines: Vec<Engine<T>>,
    books: B,
    state: watch::Sender<PriceCheckState>,
    clock: W,
    history: Option<Recorder>,
    preferences: watch::Receiver<Preferences>,
    /// `None` until a search succeeds. Held while a search starts and
    /// cancels older requests, so one that lost the race never cancels the
    /// newest one
    page: Mutex<Option<Page>>,
}

impl<T: HttpTransport, W: WallClock> PriceChecker<T, W> {
    /// A checker without games or estimates that publishes to `state` and
    /// uses the default settings
    #[must_use]
    pub fn new(state: watch::Sender<PriceCheckState>, clock: W) -> Self {
        Self {
            engines: Vec::new(),
            books: (),
            state,
            clock,
            history: None,
            preferences: Preferences::unchanging(),
            page: Mutex::new(None),
        }
    }

    /// Tell `history` about every check and the prices it shows
    #[must_use]
    pub fn with_history(mut self, history: Recorder) -> Self {
        self.history = Some(history);
        self
    }

    /// Search and show prices as `preferences` say, also after they change
    #[must_use]
    pub fn with_preferences(mut self, preferences: watch::Receiver<Preferences>) -> Self {
        self.preferences = preferences;
        self
    }

    /// Estimate prices from `books`
    #[must_use]
    pub fn with_books<B: PriceBooks>(self, books: B) -> PriceChecker<T, W, B> {
        PriceChecker {
            engines: self.engines,
            books,
            state: self.state,
            clock: self.clock,
            history: self.history,
            preferences: self.preferences,
            page: self.page,
        }
    }
}

impl<T: HttpTransport, W: WallClock, B: PriceBooks> PriceChecker<T, W, B> {
    /// Check items of `data`'s game with `client`, replacing that game's
    /// earlier data and client
    #[must_use]
    pub fn with_game(mut self, data: GameData, client: TradeClient<T>) -> Self {
        let game = data.game();
        self.engines.retain(|engine| engine.data.game() != game);
        self.engines.push(Engine { data, client });
        self
    }

    /// Price `text` as an item of `game` in the league of the settings
    ///
    /// Publishes the card with [`Prices::Loading`] before the first request,
    /// then the listings or the failure and the estimate as they arrive,
    /// unless a newer check replaced this one. Returns once all are
    /// published.
    ///
    /// # Errors
    ///
    /// Returns [`CheckError`], publishing nothing, when `game` has no data
    /// or the text is not one of its items.
    pub async fn check(&self, game: Game, text: &str) -> Result<CheckId, CheckError> {
        let engine = self.engine(game).ok_or(CheckError::Unsupported(game))?;
        let card = engine.data.prepare(text)?;
        let item = card.item.clone();
        let mut query = card.query.clone();
        let (id, terms, listings) = {
            let mut page = self.page();
            let (id, search, terms) = self.publish(card);
            query.status = terms.status;
            for other in &self.engines {
                if other.data.game() != game {
                    other.client.cancel();
                }
            }
            let listings = self.search(&mut page, engine, search, &terms, &query);
            drop(page);
            (id, terms, listings)
        };
        let unpriced = (!terms.league_ended).then_some(Unpriced {
            check: id,
            item,
            league: terms.league,
        });
        let estimate = async {
            if let Some(unpriced) = unpriced {
                self.estimate(unpriced).await;
            }
        };
        tokio::join!(listings, estimate);
        Ok(id)
    }

    /// Run the card's requests until every sender is dropped, and keep the
    /// card in line with the settings
    ///
    /// A request that no longer fits the newest check or search does
    /// nothing. A new search drops the request in flight, as it replaces
    /// what that would have found. The lookup of an estimate goes on, as it
    /// is the same for every search of the item.
    pub async fn serve(&self, mut requests: mpsc::Receiver<Request>) {
        let mut running: Running<'_> = Box::pin(pending());
        let mut pricing: Running<'_> = Box::pin(pending());
        // What `pricing` is about
        let mut sought = None;
        let mut preferences = self.preferences.clone();
        self.follow();
        loop {
            tokio::select! {
                request = requests.recv() => match request {
                    Some(request) => {
                        let Some(started) = self.start(request) else {
                            continue;
                        };
                        running = started.listings;
                        if let Some(unpriced) = started.unpriced {
                            let about = Some((unpriced.check, unpriced.league.clone()));
                            if sought != about {
                                sought = about;
                                pricing = Box::pin(self.estimate(unpriced));
                            }
                        }
                    }
                    None => return,
                },
                () = &mut running => running = Box::pin(pending()),
                () = &mut pricing => {
                    pricing = Box::pin(pending());
                    sought = None;
                }
                Ok(()) = preferences.changed() => self.follow(),
            }
        }
    }

    /// Bring the newest check in line with the settings
    ///
    /// This only marks what the next search uses. It never starts one, which
    /// is up to the user.
    fn follow(&self) {
        self.update(|check| {
            let chosen = self.chosen(check.card.item.game());
            let terms = SearchTerms::from(&*chosen);
            let mut changed = check.terms != terms;
            check.terms = terms;
            if let Some(estimate) = &mut check.estimate {
                changed |= estimate.currency != chosen.currency;
                estimate.currency = chosen.currency;
            }
            changed
        });
    }

    /// What the user chose for `game`
    fn chosen(&self, game: Game) -> Arc<GamePreferences> {
        Arc::clone(self.preferences.borrow().game(game))
    }

    /// Start `request`, or `None` when it is out of date
    fn start(&self, request: Request) -> Option<Started<'_>> {
        match request {
            Request::Search { check, query } => self.search_again(check, &query),
            Request::More(search) => self.more(search),
            Request::Reopen(reopen) => {
                self.reopen(reopen);
                None
            }
        }
    }

    /// Show an item from the history again, unless an item was copied since
    /// the user asked for it
    ///
    /// The older check's requests end, and none starts.
    fn reopen(&self, reopen: Reopen) {
        let Some(engine) = self.engine(reopen.game) else {
            return self.record(Event::NotReopened);
        };
        let Ok(card) = engine.data.prepare(reopen.text.as_str()) else {
            return self.record(Event::Unreadable(reopen.entry));
        };
        let mut page = self.page();
        let replaced = self.state.send_if_modified(|state| {
            let superseded = matches!(state, PriceCheckState::Active(newest)
                if newest.reopened.is_none() && Some(newest.id) != reopen.over);
            if !superseded {
                let earlier = Earlier {
                    entry: reopen.entry,
                    league: reopen.league,
                    reopened: reopen.earlier,
                };
                self.replace(state, card, Some(earlier));
            }
            !superseded
        });
        if replaced {
            for engine in &self.engines {
                engine.client.cancel();
            }
            *page = None;
        }
        drop(page);
    }

    /// Search for the edited `query` with the terms of the settings
    fn search_again(&self, id: CheckId, query: &TradeQuery) -> Option<Started<'_>> {
        let mut page = self.page();
        let engine = self.engine(query.game)?;
        let terms = SearchTerms::from(&*self.chosen(query.game));
        let query = &TradeQuery {
            status: terms.status,
            ..query.clone()
        };
        let mut started = None;
        self.update(|check| {
            // A second click on Search must not cost a second request
            let in_flight = check.prices == Prices::Loading
                && check.league == terms.league
                && check.searched.same_search(query);
            let current = check.id == id && check.card.item.game() == query.game && !in_flight;
            if current {
                if check.league != terms.league {
                    // Another league has other prices
                    check.estimate = None;
                }
                check.search = SearchId(check.search.0.wrapping_add(1));
                check.searched.clone_from(query);
                check.prices = Prices::Loading;
                check.league.clone_from(&terms.league);
                check.terms.clone_from(&terms);
                let unpriced = check.estimate.is_none() && !terms.league_ended;
                let unpriced = unpriced.then(|| Unpriced {
                    check: id,
                    item: check.card.item.clone(),
                    league: terms.league.clone(),
                });
                started = Some((check.search, unpriced));
            }
            current
        });
        let (search, unpriced) = started?;
        let listings = self.search(&mut page, engine, search, &terms, query);
        drop(page);
        Some(Started {
            listings: Box::pin(listings),
            unpriced,
        })
    }

    /// Search the league of `terms` for `query` and publish the first
    /// listings as those of `search`
    ///
    /// The call itself cancels the client's older requests. A league that
    /// ended gets no request, because the trade site counts refused ones
    /// towards a ban.
    fn search<'a>(
        &'a self,
        page: &mut Option<Page>,
        engine: &'a Engine<T>,
        search: SearchId,
        terms: &SearchTerms,
        query: &TradeQuery,
    ) -> impl Future<Output = ()> + Send + use<'a, T, W, B> {
        *page = None;
        let request = if terms.league_ended {
            engine.client.cancel();
            None
        } else {
            Some(engine.client.price_check(&terms.league, query))
        };
        async move {
            let found = match request {
                Some(request) => request.await.map_err(|error| self.failure(&error)),
                None => Err(Failure::LeagueEnded),
            };
            let prices = match found {
                Ok(check) => {
                    let page = Page {
                        search,
                        game: engine.data.game(),
                        next: check.fetched,
                        found: check.search,
                    };
                    let results = Results {
                        total: page.found.total,
                        inexact: page.found.inexact,
                        listings: check.listings.listings,
                        more: page.more(),
                    };
                    // Kept before publishing, so a view that sees the
                    // listings can ask for more at once
                    self.keep(page);
                    Prices::Listed(results)
                }
                Err(failure) => Prices::Failed(failure),
            };
            self.update(|check| {
                let newest = check.search == search;
                if newest {
                    check.prices = prices;
                    // An estimate leads, and was recorded when it arrived
                    if check.estimate.is_none() {
                        self.record_price(check);
                    }
                }
                newest
            });
        }
    }

    /// Publish `card` as the newest check, about to search with the terms of
    /// the settings
    fn publish(&self, card: ItemCard) -> (CheckId, SearchId, SearchTerms) {
        let terms = SearchTerms::from(&*self.chosen(card.item.game()));
        let mut published = (CheckId(0), SearchId(0), terms);
        self.state
            .send_modify(|state| published = self.replace(state, card, None));
        published
    }

    /// Make `card` the newest check, with the ids after the replaced check's,
    /// and record it
    ///
    /// `earlier` is what the history knows about a reopened item, whose old
    /// price is from the league there.
    fn replace(
        &self,
        state: &mut PriceCheckState,
        mut card: ItemCard,
        earlier: Option<Earlier>,
    ) -> (CheckId, SearchId, SearchTerms) {
        let terms = SearchTerms::from(&*self.chosen(card.item.game()));
        card.query.status = terms.status;
        let (id, search) = match state {
            PriceCheckState::Active(replaced) => (
                CheckId(replaced.id.0.wrapping_add(1)),
                SearchId(replaced.search.0.wrapping_add(1)),
            ),
            PriceCheckState::Idle => (CheckId(0), SearchId(0)),
        };
        let (entry, league, reopened) = match earlier {
            Some(earlier) => (Some(earlier.entry), earlier.league, Some(earlier.reopened)),
            None => (None, terms.league.clone(), None),
        };
        let check = PriceCheck {
            id,
            league,
            terms: terms.clone(),
            searched: card.query.clone(),
            card,
            estimate: None,
            search,
            prices: match reopened {
                Some(_) => Prices::Unsearched,
                None => Prices::Loading,
            },
            reopened,
        };
        self.record(Event::checked(&check, entry, self.clock.unix_now()));
        *state = PriceCheckState::Active(Arc::new(check));
        (id, search, terms)
    }

    /// Record the price `check` shows now
    fn record_price(&self, check: &PriceCheck) {
        if let Some(price) = ShownPrice::of(check) {
            self.record(Event::Priced {
                check: check.id,
                league: check.league.clone(),
                price,
                at: self.clock.unix_now(),
            });
        }
    }

    /// Tell the history, if there is one
    ///
    /// Called while the state is locked, so events arrive in the order of
    /// the changes they are about.
    fn record(&self, event: Event) {
        if let Some(history) = &self.history {
            history.send(event);
        }
    }

    /// Change the newest check and publish it if `change` returns true
    fn update(&self, change: impl FnOnce(&mut PriceCheck) -> bool) -> bool {
        self.state.send_if_modified(|state| match state {
            PriceCheckState::Active(check) => change(Arc::make_mut(check)),
            PriceCheckState::Idle => false,
        })
    }

    fn is_newest(&self, search: SearchId) -> bool {
        matches!(&*self.state.borrow(), PriceCheckState::Active(check) if check.search == search)
    }

    fn failure(&self, error: &TradeError) -> Failure {
        Failure::of(error, TokioClock.now(), self.clock.unix_now())
    }

    fn engine(&self, game: Game) -> Option<&Engine<T>> {
        self.engines
            .iter()
            .find(|engine| engine.data.game() == game)
    }

    fn page(&self) -> MutexGuard<'_, Option<Page>> {
        self.page.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
