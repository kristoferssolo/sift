//! The checker: runs searches and fetches and publishes what they find

use std::{
    future::{Future, pending},
    ops::Range,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use sift_game::{Clock as _, Game, LeagueId};
use sift_net::{HttpTransport, TokioClock, TradeClient, TradeError};
use sift_trade::{FETCH_LIMIT, FetchResult, SearchResult, TradeQuery};
use tokio::sync::{mpsc, watch};

use crate::{
    price_check::{
        CheckError, CheckId, Estimate, Failure, GameData, ItemCard, More, PriceBooks, PriceCheck,
        PriceCheckState, Prices, Request, Results, SearchId,
    },
    pricing::{SystemWallClock, WallClock},
};

type Running<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

/// One game's data and trade client
struct Engine<T> {
    data: GameData,
    client: TradeClient<T>,
}

/// The newest search and how far its listings are fetched
struct Page {
    search: SearchId,
    game: Game,
    found: SearchResult,
    /// Index of the first listing not fetched yet
    next: usize,
}

impl Page {
    /// The listings the next fetch asks for; empty after the last page
    fn range(&self) -> Range<usize> {
        let end = self
            .next
            .saturating_add(FETCH_LIMIT)
            .min(self.found.ids.len());
        self.next..end
    }

    fn more(&self) -> More {
        if self.range().is_empty() {
            More::None
        } else {
            More::Available
        }
    }
}

/// Runs price checks and publishes their state
pub struct PriceChecker<T, W = SystemWallClock, B = ()> {
    engines: Vec<Engine<T>>,
    books: B,
    state: watch::Sender<PriceCheckState>,
    clock: W,
    /// `None` until a search succeeds. Held while a search starts and
    /// cancels older requests, so one that lost the race never cancels the
    /// newest one
    page: Mutex<Option<Page>>,
}

impl<T: HttpTransport, W: WallClock> PriceChecker<T, W> {
    /// A checker without games or estimates that publishes to `state`
    #[must_use]
    pub const fn new(state: watch::Sender<PriceCheckState>, clock: W) -> Self {
        Self {
            engines: Vec::new(),
            books: (),
            state,
            clock,
            page: Mutex::new(None),
        }
    }

    /// Estimate prices from `books`
    #[must_use]
    pub fn with_books<B: PriceBooks>(self, books: B) -> PriceChecker<T, W, B> {
        PriceChecker {
            engines: self.engines,
            books,
            state: self.state,
            clock: self.clock,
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

    /// Price `text` as an item of `game` in `league`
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
    pub async fn check(
        &self,
        game: Game,
        text: &str,
        league: LeagueId,
    ) -> Result<CheckId, CheckError> {
        let engine = self.engine(game).ok_or(CheckError::Unsupported(game))?;
        let card = engine.data.prepare(text)?;
        let item = card.item.clone();
        let query = card.query.clone();
        let (id, listings) = {
            let mut page = self.page();
            let (id, search) = self.publish(card, league.clone());
            for other in &self.engines {
                if other.data.game() != game {
                    other.client.cancel();
                }
            }
            let listings = self.search(&mut page, engine, search, &league, &query);
            drop(page);
            (id, listings)
        };
        let estimate = async {
            if let Some(book) = self.books.price_book(game, &league).await
                && let Some(estimate) = Estimate::of(&item, &book)
            {
                self.update(|check| {
                    let newest = check.id == id;
                    if newest {
                        check.estimate = Some(estimate);
                    }
                    newest
                });
            }
        };
        tokio::join!(listings, estimate);
        Ok(id)
    }

    /// Run the card's requests until every sender is dropped
    ///
    /// A request that no longer fits the newest check or search does
    /// nothing. A new search drops the request in flight, as it replaces
    /// what that would have found.
    pub async fn serve(&self, mut requests: mpsc::Receiver<Request>) {
        let mut running: Running<'_> = Box::pin(pending());
        loop {
            tokio::select! {
                request = requests.recv() => match request {
                    Some(request) => {
                        if let Some(started) = self.start(request) {
                            running = started;
                        }
                    }
                    None => return,
                },
                () = &mut running => running = Box::pin(pending()),
            }
        }
    }

    /// Start `request`, or `None` when it is out of date
    fn start(&self, request: Request) -> Option<Running<'_>> {
        match request {
            Request::Search { check, query } => self.search_again(check, &query),
            Request::More(search) => self.more(search),
        }
    }

    fn search_again(&self, id: CheckId, query: &TradeQuery) -> Option<Running<'_>> {
        let mut page = self.page();
        let engine = self.engine(query.game)?;
        let mut started = None;
        self.update(|check| {
            // A second click on Search must not cost a second request
            let in_flight = check.prices == Prices::Loading && check.searched.same_search(query);
            let current = check.id == id && check.card.item.game() == query.game && !in_flight;
            if current {
                check.search = SearchId(check.search.0.wrapping_add(1));
                check.searched.clone_from(query);
                check.prices = Prices::Loading;
                started = Some((check.search, check.league.clone()));
            }
            current
        });
        let (search, league) = started?;
        let request = self.search(&mut page, engine, search, &league, query);
        drop(page);
        Some(Box::pin(request))
    }

    /// Search `league` for `query` and publish the first listings as those
    /// of `search`
    ///
    /// The call itself cancels the client's older requests.
    fn search<'a>(
        &'a self,
        page: &mut Option<Page>,
        engine: &'a Engine<T>,
        search: SearchId,
        league: &LeagueId,
        query: &TradeQuery,
    ) -> impl Future<Output = ()> + Send + use<'a, T, W, B> {
        *page = None;
        let request = engine.client.price_check(league, query);
        async move {
            let prices = match request.await {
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
                Err(error) => Prices::Failed(self.failure(&error)),
            };
            self.update(|check| {
                let newest = check.search == search;
                if newest {
                    check.prices = prices;
                }
                newest
            });
        }
    }

    /// Remember `page` unless a newer search has started
    fn keep(&self, page: Page) {
        let mut kept = self.page();
        if self.is_newest(page.search) {
            *kept = Some(page);
        }
    }

    /// Fetch the next page of `search`; `None` when it is not the newest
    /// search, has no more listings or is already fetching them
    fn more(&self, search: SearchId) -> Option<Running<'_>> {
        let page = self.page();
        let current = page.as_ref().filter(|page| page.search == search)?;
        let range = current.range();
        let engine = self.engine(current.game)?;
        if range.is_empty() || !self.set_more(search, More::Loading) {
            return None;
        }
        let end = range.end;
        let request = engine.client.fetch(&current.found, range);
        drop(page);
        Some(Box::pin(async move {
            let fetched = request.await;
            self.finish_more(search, end, fetched);
        }))
    }

    fn finish_more(&self, search: SearchId, end: usize, fetched: Result<FetchResult, TradeError>) {
        match fetched {
            Ok(fetched) => {
                let Some(more) = self.advance(search, end) else {
                    return;
                };
                self.update_results(search, |results| {
                    results.listings.extend(fetched.listings);
                    results.more = more;
                    true
                });
            }
            Err(error) => {
                self.set_more(search, More::Failed(self.failure(&error)));
            }
        }
    }

    /// Move `search` on to the listing at `next`; `None` when a newer search
    /// replaced it
    fn advance(&self, search: SearchId, next: usize) -> Option<More> {
        let mut page = self.page();
        let current = page.as_mut().filter(|page| page.search == search);
        let more = current.map(|current| {
            current.next = next;
            current.more()
        });
        drop(page);
        more
    }

    /// Publish `more` for `search`; returns whether it changed
    fn set_more(&self, search: SearchId, more: More) -> bool {
        self.update_results(search, |results| {
            let changed = results.more != more;
            results.more = more;
            changed
        })
    }

    fn update_results(&self, search: SearchId, change: impl FnOnce(&mut Results) -> bool) -> bool {
        self.update(|check| match &mut check.prices {
            Prices::Listed(results) if check.search == search => change(results),
            _ => false,
        })
    }

    /// Publish `card` as the newest check, with the ids after the replaced
    /// check's
    fn publish(&self, card: ItemCard, league: LeagueId) -> (CheckId, SearchId) {
        let mut ids = (CheckId(0), SearchId(0));
        self.state.send_modify(|state| {
            if let PriceCheckState::Active(replaced) = state {
                ids = (
                    CheckId(replaced.id.0.wrapping_add(1)),
                    SearchId(replaced.search.0.wrapping_add(1)),
                );
            }
            let (id, search) = ids;
            *state = PriceCheckState::Active(Arc::new(PriceCheck {
                id,
                league,
                searched: card.query.clone(),
                card,
                estimate: None,
                search,
                prices: Prices::Loading,
            }));
        });
        ids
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
