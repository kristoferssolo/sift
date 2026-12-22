//! Price checks through the fixture transport and the real rate limiter
#![cfg(test)]

use std::{
    future::{self, Future},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use sift_game::{Game, LeagueId};
use sift_net::{
    FixtureTransport, HttpRequest, HttpResponse, HttpTransport, Method, TokioClock, TradeClient,
    TradeError, TransportError,
};
use sift_trade::{
    ApiErrorCode, FETCH, Presence, PriceKind, RateLimiter, ResponseError, SEARCH, SearchResult,
    Throttle, Toggle, TradeApi, TradeQuery,
};
use tokio::{runtime::Builder, sync::Notify, task};

fn block_on<F: Future>(future: F) -> F::Output {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(future)
}

fn cassette(name: &str) -> FixtureTransport {
    let path = format!("{}/tests/fixtures/trade/{name}", env!("CARGO_MANIFEST_DIR"));
    FixtureTransport::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn client<T: HttpTransport>(transport: T, game: Game) -> TradeClient<T> {
    TradeClient::new(transport, TradeApi::new(game), RateLimiter::new(TokioClock))
}

fn league(name: &str) -> LeagueId {
    LeagueId(name.to_owned())
}

fn query(game: Game, base: &str) -> TradeQuery {
    let mut query = TradeQuery::new(game);
    query.base_type = Some(Toggle::on(base.to_owned()));
    query
}

#[test]
fn poe2_price_check_searches_then_fetches() {
    let client = client(cassette("poe2-price-check.json"), Game::Poe2);
    let query = query(Game::Poe2, "Rider Bow");
    let check = block_on(client.price_check(&league("Conquerors of Wraeclast"), &query)).unwrap();

    assert_eq!(check.search.total, 3);
    assert_eq!(check.listings.gone, 1);
    let [first, second] = check.listings.listings.as_slice() else {
        panic!("expected two listings, got {:?}", check.listings);
    };
    let price = first.price.as_ref().unwrap();
    assert_eq!((price.amount, price.currency.as_str()), (2.0, "exalted"));
    assert_eq!(price.kind, PriceKind::Buyout);
    assert!(first.instant_buyout);
    assert_eq!(first.seller.presence, Presence::Offline);
    assert_eq!(first.item.name.as_deref(), Some("Oblivion Strike"));
    assert_eq!(first.listed.unix_seconds(), 1_797_792_471);
    assert_eq!(second.price.as_ref().unwrap().amount, 0.5);
    assert_eq!(second.seller.presence, Presence::Online);
    assert!(second.item.corrupted);

    let sent = client.transport().received();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body, Some(query.to_body().unwrap().into_bytes()));
    assert!(
        sent.iter()
            .all(|request| has_header(request, "Accept", "application/json"))
    );
    assert!(has_header(&sent[0], "Content-Type", "application/json"));
    assert_eq!(client.transport().remaining(), 0);
    client.with_limiter(|limiter| {
        assert_eq!(
            limiter.policy_of(&SEARCH),
            Some("trade-search-request-limit")
        );
        assert_eq!(limiter.policy_of(&FETCH), Some("trade-fetch-request-limit"));
    });
}

fn has_header(request: &HttpRequest, name: &str, value: &str) -> bool {
    request
        .headers
        .iter()
        .any(|(key, found)| key == name && found == value)
}

#[test]
fn poe1_fetches_the_first_ten_and_pages_only_when_asked() {
    let client = client(cassette("poe1-price-check.json"), Game::Poe1);
    block_on(async {
        let check = client
            .price_check(&league("Covens"), &query(Game::Poe1, "Vaal Regalia"))
            .await
            .unwrap();
        assert_eq!((check.search.total, check.search.ids.len()), (57, 12));
        assert_eq!(check.listings.listings.len(), 2);
        assert_eq!(check.listings.gone, 8);
        let afk = &check.listings.listings[1];
        assert_eq!(afk.seller.presence, Presence::Afk);
        assert_eq!(afk.seller.character.as_deref(), Some("OtherChar"));
        assert_eq!(client.transport().remaining(), 1);

        let more = client.fetch(&check.search, 10..12).await.unwrap();
        assert_eq!(more.gone, 2);
    });
    assert_eq!(client.transport().remaining(), 0);
}

#[test]
fn a_search_without_matches_sends_no_fetch() {
    let client = client(cassette("poe1-no-matches.json"), Game::Poe1);
    let check = block_on(client.price_check(&league("Covens"), &query(Game::Poe1, "Gold Ring")));
    let check = check.unwrap();
    assert_eq!(check.search.total, 0);
    assert_eq!(check.listings.listings, []);
    assert_eq!(client.transport().received().len(), 1);
}

#[test]
fn a_rejected_query_is_reported_and_not_retried() {
    let client = client(cassette("poe2-invalid-query.json"), Game::Poe2);
    let result = block_on(client.price_check(&league("Standard"), &query(Game::Poe2, "Rider Bow")));
    assert!(matches!(
        result,
        Err(TradeError::Response(ResponseError::Api {
            status: 400,
            code: ApiErrorCode::InvalidQuery,
            ..
        }))
    ));
    assert_eq!(client.transport().received().len(), 1);
}

#[test]
fn a_throttled_fetch_locks_its_policy_without_retrying() {
    let client = client(cassette("poe1-throttled-fetch.json"), Game::Poe1);
    block_on(async {
        let result = client
            .price_check(&league("Covens"), &query(Game::Poe1, "Vaal Regalia"))
            .await;
        assert!(matches!(
            result,
            Err(TradeError::Throttled(Throttle::RateLimited { .. }))
        ));
        assert_eq!(client.transport().received().len(), 2);

        // Paging the same search waits for the 60 s lock, which is beyond
        // the 10 s wait limit, so it fails without sending
        let search =
            sift_trade::SearchResult::parse(200, br#"{"id":"Wm3Rt8Zb","result":["a1"],"total":1}"#)
                .unwrap();
        let paged = client.fetch(&search, 0..1).await;
        assert!(matches!(paged, Err(TradeError::RateLimited { .. })));
        assert_eq!(client.transport().received().len(), 2);
    });
}

/// Holds the first request on the wire until the test lets go, and
/// answers the rest from a cassette
struct Gated {
    inner: FixtureTransport,
    hold_first: AtomicBool,
    on_wire: Arc<Notify>,
}

impl Gated {
    fn new(inner: FixtureTransport) -> (Self, Arc<Notify>) {
        let on_wire = Arc::new(Notify::new());
        let gated = Self {
            inner,
            hold_first: AtomicBool::new(true),
            on_wire: Arc::clone(&on_wire),
        };
        (gated, on_wire)
    }
}

impl HttpTransport for Gated {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let hold = self.hold_first.swap(false, Ordering::SeqCst);
        async move {
            if hold {
                assert_eq!(request.method, Method::Post);
                self.on_wire.notify_one();
                future::pending::<()>().await;
            }
            self.inner.send(request).await
        }
    }
}

#[test]
fn a_new_price_check_cancels_the_one_in_flight() {
    let (gated, on_wire) = Gated::new(cassette("poe2-price-check.json"));
    let client = Arc::new(client(gated, Game::Poe2));
    let league = league("Conquerors of Wraeclast");
    let query = query(Game::Poe2, "Rider Bow");
    block_on(async {
        let first = task::spawn({
            let (client, league, query) = (Arc::clone(&client), league.clone(), query.clone());
            async move { client.price_check(&league, &query).await }
        });
        on_wire.notified().await;
        let started = tokio::time::Instant::now();

        // The first search was a policy discovery; abandoning it frees the
        // slot after the limiter's discovery backoff
        let second = client.price_check(&league, &query).await.unwrap();
        assert_eq!(second.listings.listings.len(), 2);
        assert!(started.elapsed() >= Duration::from_secs(5));
        assert!(matches!(first.await.unwrap(), Err(TradeError::Cancelled)));
    });
    assert_eq!(client.transport().inner.remaining(), 0);
}

#[test]
fn the_last_call_wins_even_when_an_older_one_is_polled_later() {
    let client = client(cassette("poe2-price-check.json"), Game::Poe2);
    let league = league("Conquerors of Wraeclast");
    let query = query(Game::Poe2, "Rider Bow");
    block_on(async {
        let older = client.price_check(&league, &query);
        let newer = client.price_check(&league, &query);
        assert!(matches!(older.await, Err(TradeError::Cancelled)));
        assert_eq!(newer.await.unwrap().search.total, 3);
    });
}

#[test]
fn aborting_a_price_check_abandons_its_permit() {
    let (gated, on_wire) = Gated::new(cassette("poe2-price-check.json"));
    let client = Arc::new(client(gated, Game::Poe2));
    let league = league("Conquerors of Wraeclast");
    let query = query(Game::Poe2, "Rider Bow");
    block_on(async {
        let first = task::spawn({
            let (client, league, query) = (Arc::clone(&client), league.clone(), query.clone());
            async move { client.price_check(&league, &query).await }
        });
        on_wire.notified().await;
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());

        // Without the abandon, the discovery would stay in flight forever
        let check = client.price_check(&league, &query).await;
        assert_eq!(check.unwrap().search.total, 3);
    });
}

#[test]
fn a_check_waiting_for_a_permit_is_cancelled_before_sending() {
    // An empty cassette fails the first search, which ends the discovery
    // without a policy and starts the limiter's backoff
    let client = Arc::new(client(FixtureTransport::default(), Game::Poe1));
    let league = league("Covens");
    let query = query(Game::Poe1, "Vaal Regalia");
    block_on(async {
        let failed = client.price_check(&league, &query).await;
        assert!(matches!(failed, Err(TradeError::Transport(_))));

        let waiting = task::spawn({
            let (client, league, query) = (Arc::clone(&client), league.clone(), query.clone());
            async move { client.price_check(&league, &query).await }
        });
        task::yield_now().await;
        client.cancel();
        assert!(matches!(waiting.await.unwrap(), Err(TradeError::Cancelled)));
    });
    assert_eq!(client.transport().received().len(), 1);
}

#[test]
fn a_busy_limiter_fails_after_the_wait_limit_without_sending() {
    let (gated, on_wire) = Gated::new(FixtureTransport::default());
    let client = Arc::new(client(gated, Game::Poe2));
    block_on(async {
        let first = task::spawn({
            let client = Arc::clone(&client);
            async move {
                client
                    .price_check(&league("Standard"), &query(Game::Poe2, "Rider Bow"))
                    .await
            }
        });
        on_wire.notified().await;

        // The held search is a policy discovery, so a fetch, whose policy is
        // unknown too, may not start until it ends
        let started = tokio::time::Instant::now();
        let search = SearchResult::parse(200, br#"{"id":"Q1","result":["a1"],"total":1}"#).unwrap();
        let paged = client.fetch(&search, 0..1).await;
        assert!(matches!(paged, Err(TradeError::Busy)));
        assert_eq!(started.elapsed(), Duration::from_secs(10));
        first.abort();
    });
    assert_eq!(client.transport().inner.received().len(), 0);
}
