//! Price checks through the fixture transport and the real rate limiter
#![cfg(test)]

mod limits;
mod paging;

use std::{
    cmp::Ordering,
    collections::HashSet,
    fs,
    future::{Future, ready},
    sync::{Arc, Mutex},
    time::Duration,
};

use sift_core::{
    channels,
    price_check::{
        CheckError, Failure, GameData, More, PriceBooks, PriceCheck, PriceCheckState, PriceChecker,
        Prices, Request, Results, SearchId,
    },
    pricing::{Age, Fetched, WallClock},
};
use sift_filter::{Document, Visibility};
use sift_game::{Game, LeagueId};
use sift_net::{
    FixtureTransport, HttpRequest, HttpResponse, HttpTransport, TokioClock, TradeClient,
    TransportError,
};
use sift_pricing::{PriceBook, PriceLine, Rates, Source};
use sift_trade::{RateLimiter, TradeApi, TradeQuery};
use tokio::{
    runtime::Builder,
    sync::{Semaphore, mpsc, watch},
};

/// 2026-12-21 16:20 UTC, minutes after the cassettes' listings
const NOW: u64 = 1_797_870_000;

#[derive(Clone, Copy)]
struct Fixed;

impl WallClock for Fixed {
    fn unix_now(&self) -> u64 {
        NOW
    }
}

/// A transport that sends a request only once the test releases it
struct Gated {
    inner: FixtureTransport,
    gate: Arc<Semaphore>,
}

impl HttpTransport for Gated {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        if let Ok(permit) = self.gate.acquire().await {
            permit.forget();
        }
        self.inner.send(request).await
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(future)
}

fn read(path: &str) -> String {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn cassette(name: &str) -> FixtureTransport {
    FixtureTransport::from_json(&read(&format!("tests/fixtures/price_check/{name}"))).unwrap()
}

fn item(game: Game) -> String {
    match game {
        Game::Poe1 => read("../sift-item/tests/fixtures/poe1/rare-ring-basic.txt"),
        Game::Poe2 => read("../sift-item/tests/fixtures/poe2/ee2-rare-with-implicit.txt"),
    }
}

fn client<T: HttpTransport>(transport: T, game: Game) -> TradeClient<T> {
    TradeClient::new(transport, TradeApi::new(game), RateLimiter::new(TokioClock))
}

fn data(game: Game) -> GameData {
    let filter = Document::parse("Show\n  Rarity Rare\n  Class \"Rings\"\n", game);
    GameData::baseline(game).unwrap().with_filter(filter)
}

fn standard() -> LeagueId {
    LeagueId("Standard".to_owned())
}

#[test]
fn the_card_shows_before_its_listings() {
    let (handle, core) = channels(Game::Poe2);
    let gate = Arc::new(Semaphore::new(0));
    let transport = Gated {
        inner: cassette("poe2-ring.json"),
        gate: Arc::clone(&gate),
    };
    let checker = Arc::new(
        PriceChecker::new(core.price_check, Fixed)
            .with_game(data(Game::Poe2), client(transport, Game::Poe2)),
    );
    let mut updates = handle.price_check;

    block_on(async move {
        let task = tokio::spawn({
            let checker = Arc::clone(&checker);
            async move {
                checker
                    .check(Game::Poe2, &item(Game::Poe2), standard())
                    .await
            }
        });
        updates.changed().await.unwrap();
        let PriceCheckState::Active(check) = updates.borrow_and_update().clone() else {
            panic!("expected a card");
        };
        assert_eq!(check.prices, Prices::Loading);
        assert_eq!(check.card.item.name(), "Rune Loop");
        assert_eq!(check.card.verdict, Some(Visibility::Show));
        assert_eq!(check.league, standard());

        gate.add_permits(2);
        let id = task.await.unwrap().unwrap();
        assert_eq!(id, check.id);
        let PriceCheckState::Active(check) = updates.borrow_and_update().clone() else {
            panic!("expected a card");
        };
        let Prices::Listed(results) = &check.prices else {
            panic!("expected listings, got {:?}", check.prices);
        };
        assert_eq!(results.total, 18);
        assert_eq!(results.more, More::None);
        let prices: Vec<_> = results
            .listings
            .iter()
            .map(|listing| listing.price.as_ref().map(|price| price.amount))
            .collect();
        assert_eq!(prices, [Some(2.0), Some(2.0), Some(3.0), Some(4.0)]);
    });
}

#[test]
fn a_search_without_matches_lists_nothing() {
    let (handle, core) = channels(Game::Poe1);
    let checker = PriceChecker::new(core.price_check, Fixed).with_game(
        data(Game::Poe1),
        client(cassette("poe1-no-matches.json"), Game::Poe1),
    );
    block_on(checker.check(Game::Poe1, &item(Game::Poe1), standard())).unwrap();
    let PriceCheckState::Active(check) = handle.price_check.borrow().clone() else {
        panic!("expected a card");
    };
    let Prices::Listed(results) = &check.prices else {
        panic!("expected listings, got {:?}", check.prices);
    };
    assert_eq!(results.total, 0);
    assert_eq!(results.listings.len(), 0);
}

#[test]
fn a_throttled_fetch_reports_the_wait() {
    let (handle, core) = channels(Game::Poe2);
    let checker = PriceChecker::new(core.price_check, Fixed).with_game(
        data(Game::Poe2),
        client(cassette("poe2-throttled.json"), Game::Poe2),
    );
    block_on(checker.check(Game::Poe2, &item(Game::Poe2), standard())).unwrap();
    let PriceCheckState::Active(check) = handle.price_check.borrow().clone() else {
        panic!("expected a card");
    };
    assert_eq!(
        check.prices,
        Prices::Failed(Failure::RateLimited { until: NOW + 60 })
    );
}

#[test]
fn an_unknown_game_or_text_publishes_nothing() {
    let (handle, core) = channels(Game::Poe1);
    let checker = PriceChecker::new(core.price_check, Fixed).with_game(
        data(Game::Poe1),
        client(FixtureTransport::default(), Game::Poe1),
    );
    let other = block_on(checker.check(Game::Poe2, &item(Game::Poe2), standard()));
    assert!(matches!(other, Err(CheckError::Unsupported(Game::Poe2))));
    let garbage = block_on(checker.check(Game::Poe1, "not an item", standard()));
    assert!(matches!(garbage, Err(CheckError::Prepare(_))));
    assert_eq!(*handle.price_check.borrow(), PriceCheckState::Idle);
}

#[test]
fn a_check_of_the_other_game_cancels_the_older_requests() {
    let (handle, core) = channels(Game::Poe1);
    let gated = |name| {
        let gate = Arc::new(Semaphore::new(0));
        let transport = Gated {
            inner: cassette(name),
            gate: Arc::clone(&gate),
        };
        (transport, gate)
    };
    let (poe1, _poe1_gate) = gated("poe1-ring.json");
    let (poe2, poe2_gate) = gated("poe2-ring.json");
    let checker = Arc::new(
        PriceChecker::new(core.price_check, Fixed)
            .with_game(data(Game::Poe1), client(poe1, Game::Poe1))
            .with_game(data(Game::Poe2), client(poe2, Game::Poe2)),
    );
    block_on(async move {
        let start = |game| {
            let checker = Arc::clone(&checker);
            tokio::spawn(async move { checker.check(game, &item(game), standard()).await })
        };
        let older = start(Game::Poe1);
        tokio::task::yield_now().await;
        let newer = start(Game::Poe2);
        // The older request is never released, so only a cancellation ends it
        let older = tokio::time::timeout(Duration::from_secs(1), older).await;
        let older = older.expect("cancelled").unwrap().unwrap();
        poe2_gate.add_permits(2);
        let newer = newer.await.unwrap().unwrap();
        assert!(newer > older);

        let PriceCheckState::Active(check) = handle.price_check.borrow().clone() else {
            panic!("expected a card");
        };
        assert_eq!((check.id, check.card.item.game()), (newer, Game::Poe2));
        assert!(matches!(check.prices, Prices::Listed(_)));
    });
}

/// The newest check
fn active(state: &watch::Receiver<PriceCheckState>) -> Arc<PriceCheck> {
    match &*state.borrow() {
        PriceCheckState::Active(check) => Arc::clone(check),
        PriceCheckState::Idle => panic!("expected a card"),
    }
}

fn listed(check: &PriceCheck) -> &Results {
    match &check.prices {
        Prices::Listed(results) => results,
        prices => panic!("expected listings, got {prices:?}"),
    }
}

/// Plays a cassette from its start for every search and records the bodies
struct Replay {
    cassette: &'static str,
    playing: Mutex<Arc<FixtureTransport>>,
    searches: Arc<Mutex<Vec<String>>>,
}

impl HttpTransport for Replay {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let playing = {
            let mut playing = self.playing.lock().unwrap();
            if let Some(body) = &request.body {
                self.searches
                    .lock()
                    .unwrap()
                    .push(String::from_utf8(body.clone()).unwrap());
                *playing = Arc::new(cassette(self.cassette));
            }
            let current = Arc::clone(&playing);
            drop(playing);
            current
        };
        playing.send(request).await
    }
}

/// Prices of the `PoE1` armour's name, which only a rule for rares ignores,
/// and of one unique
struct Books;

impl PriceBooks for Books {
    fn price_book(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> impl Future<Output = Option<Fetched<PriceBook>>> + Send {
        let mut book = PriceBook::new(game, league.clone(), Rates::new("Chaos Orb"));
        for (name, variant) in [
            ("Carrion Shell", None),
            ("Starforge", Some("Infernal Sword, 6L")),
        ] {
            assert!(book.push(PriceLine {
                category: "Test".to_owned(),
                name: name.to_owned(),
                variant: variant.map(str::to_owned),
                value: 705.0,
                change: None,
                volume: None,
                typical: None,
            }));
        }
        ready(Some(Fetched {
            value: Arc::new(book),
            source: Source::PoeNinja,
            fetched_at: NOW,
            age: Age::Fresh,
        }))
    }
}

/// A served checker with one finished check
struct Served {
    checker: Arc<PriceChecker<Replay, Fixed, Books>>,
    requests: mpsc::Sender<Request>,
    state: watch::Receiver<PriceCheckState>,
    searches: Arc<Mutex<Vec<String>>>,
}

impl Served {
    async fn new(cassette: &'static str, item: &str) -> Self {
        let (handle, core) = channels(Game::Poe1);
        let searches = Arc::default();
        let transport = Replay {
            cassette,
            playing: Mutex::default(),
            searches: Arc::clone(&searches),
        };
        let checker = PriceChecker::new(core.price_check, Fixed)
            .with_books(Books)
            .with_game(data(Game::Poe1), client(transport, Game::Poe1));
        let checker = Arc::new(checker);
        let (requests, receiver) = mpsc::channel(4);
        tokio::spawn({
            let checker = Arc::clone(&checker);
            async move { checker.serve(receiver).await }
        });
        let text = read(&format!("../sift-item/tests/fixtures/poe1/{item}"));
        checker.check(Game::Poe1, &text, standard()).await.unwrap();
        Self {
            checker,
            requests,
            state: handle.price_check,
            searches,
        }
    }

    async fn armour() -> Self {
        Self::new("poe1-armour.json", "rare-body-armour-advanced.txt").await
    }

    /// Long enough for every request sent so far to finish
    async fn settle(&self) -> Arc<PriceCheck> {
        tokio::time::sleep(Duration::from_secs(5)).await;
        active(&self.state)
    }
}

#[test]
fn more_listings_arrive_page_by_page_and_only_when_asked() {
    block_on(async {
        let served = Served::armour().await;
        let first = served.settle().await;
        assert_eq!(listed(&first).listings.len(), 10);
        assert_eq!(listed(&first).more, More::Available);

        // Two requests for one page fetch it once
        for _ in 0..2 {
            let more = Request::More(first.search);
            served.requests.send(more).await.unwrap();
        }
        let second = served.settle().await;
        assert_eq!(listed(&second).more, More::None);
        let ids = listed(&second).listings.iter();
        let ids: HashSet<_> = ids.map(|listing| listing.id.clone()).collect();
        assert_eq!((ids.len(), listed(&second).listings.len()), (18, 18));

        served
            .requests
            .send(Request::More(first.search))
            .await
            .unwrap();
        assert_eq!(served.settle().await, second, "nothing is left to fetch");
    });
}

#[test]
fn searching_again_sends_the_edited_query_and_keeps_the_card() {
    block_on(async {
        let served = Served::armour().await;
        let before = active(&served.state);
        let mut query = before.card.query.clone();
        query.set_base_enabled(false);
        let search = Request::Search {
            check: before.id,
            query: query.clone(),
        };
        served.requests.send(search).await.unwrap();
        let after = served.settle().await;
        assert_eq!(after.id, before.id);
        assert!(after.search > before.search);
        assert_eq!(before.searched, before.card.query);
        assert_eq!(after.searched, query, "the prices name their search");
        assert_eq!(listed(&after).listings.len(), 10);
        let sent = served.searches.lock().unwrap().clone();
        assert_eq!(
            sent,
            [
                before.card.query.to_body().unwrap(),
                query.to_body().unwrap()
            ]
        );
    });
}

#[test]
fn requests_out_of_date_send_nothing() {
    block_on(async {
        let served = Served::armour().await;
        let old = active(&served.state);
        let text = read("../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt");
        let checked = served.checker.check(Game::Poe1, &text, standard()).await;
        let newest = active(&served.state);
        assert_eq!(checked.unwrap(), newest.id);
        for request in [
            Request::More(old.search),
            Request::More(SearchId(9)),
            Request::Search {
                check: old.id,
                query: old.card.query.clone(),
            },
            Request::Search {
                check: newest.id,
                query: TradeQuery::new(Game::Poe2),
            },
        ] {
            served.requests.send(request).await.unwrap();
        }
        assert_eq!(served.settle().await, newest);
        assert_eq!(served.searches.lock().unwrap().len(), 2);
    });
}

#[test]
fn only_items_the_book_prices_get_an_estimate() {
    block_on(async {
        let served = Served::armour().await;
        assert_eq!(active(&served.state).estimate, None, "a rare");

        let served = Served::new("poe1-unique.json", "unique-two-hand-sword-basic.txt").await;
        let estimate = active(&served.state).estimate.clone().unwrap();
        assert_eq!(estimate.price.amount.total_cmp(&705.0), Ordering::Equal);
        assert_eq!(estimate.price.currency.as_str(), "Chaos Orb");
        assert_eq!(estimate.credit, "Prices by poe.ninja");
    });
}
