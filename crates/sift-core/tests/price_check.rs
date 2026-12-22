//! Price checks through the fixture transport and the real rate limiter
#![cfg(test)]

use std::{fs, future::Future, sync::Arc, time::Duration};

use sift_core::{
    channels,
    price_check::{CheckError, Failure, GameData, PriceCheckState, PriceChecker, Prices},
    pricing::WallClock,
};
use sift_filter::{Document, Visibility};
use sift_game::{Game, LeagueId};
use sift_net::{
    FixtureTransport, HttpRequest, HttpResponse, HttpTransport, TokioClock, TradeClient,
    TransportError,
};
use sift_trade::{RateLimiter, TradeApi};
use tokio::{runtime::Builder, sync::Semaphore};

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
        assert_eq!(results.checked_at, NOW);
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
        Prices::Failed(Failure::RateLimited {
            retry_in: Duration::from_secs(60)
        })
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
