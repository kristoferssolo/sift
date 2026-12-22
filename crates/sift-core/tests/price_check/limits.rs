//! Fast clicking and editing against the limits GGG advertises
use std::{
    future::{Future, ready},
    sync::{Arc, Mutex},
    time::Duration,
};

use sift_core::{
    channels,
    price_check::{Failure, PriceChecker, Prices, Request},
};
use sift_game::Game;
use sift_net::{HttpRequest, HttpResponse, HttpTransport, TransportError};
use sift_trade::TradeQuery;
use tokio::{
    sync::mpsc,
    time::{Instant, sleep},
};

use crate::{Fixed, active, block_on, client, data, item, standard};

/// The search limits the recorded trade responses advertise, as hits and
/// seconds
const LIMITS: [(usize, u64); 3] = [(5, 10), (15, 60), (30, 300)];

/// Finds nothing and records when each search was sent
struct Counting(Arc<Mutex<Vec<Instant>>>);

impl HttpTransport for Counting {
    fn send(
        &self,
        _: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let mut sent = self.0.lock().unwrap();
        sent.push(Instant::now());
        let state: Vec<String> = LIMITS
            .iter()
            .map(|(_, period)| {
                let hits = sent.iter().filter(|at| at.elapsed().as_secs() < *period);
                format!("{}:{period}:0", hits.count())
            })
            .collect();
        drop(sent);
        let headers = [
            ("X-Rate-Limit-Policy", "trade-search-request-limit"),
            ("X-Rate-Limit-Rules", "Ip"),
            ("X-Rate-Limit-Ip", "5:10:60,15:60:300,30:300:1800"),
            ("X-Rate-Limit-Ip-State", &state.join(",")),
        ];
        ready(Ok(HttpResponse {
            status: 200,
            headers: headers
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .to_vec(),
            body: br#"{"id":"q","total":0,"result":[]}"#.to_vec(),
        }))
    }
}

/// The most searches of `sent` within any `period`
fn busiest(sent: &[Instant], period: u64) -> usize {
    let period = Duration::from_secs(period);
    let within = |from: &Instant| {
        let later = sent.iter().filter(|at| *at >= from);
        later.filter(|at| at.duration_since(*from) < period).count()
    };
    sent.iter().map(within).max().unwrap_or_default()
}

#[test]
fn hammering_search_with_a_new_query_each_time_stays_within_every_limit() {
    let (handle, core) = channels(Game::Poe1);
    let sent = Arc::default();
    let transport = Counting(Arc::clone(&sent));
    let checker = PriceChecker::new(core.price_check, Fixed)
        .with_game(data(Game::Poe1), client(transport, Game::Poe1));
    block_on(async {
        let text = item(Game::Poe1);
        checker.check(Game::Poe1, &text, standard()).await.unwrap();
        let check = active(&handle.price_check);
        let (requests, receiver) = mpsc::channel(4);
        // Three edits with a search each per second, for ten minutes
        let user = async {
            for step in 0..1800_u32 {
                let mut query = check.card.query.clone();
                query.stats[0].range.min = Some(f64::from(step));
                let check = check.id;
                let search = Request::Search { check, query };
                requests.send(search).await.unwrap();
                sleep(Duration::from_millis(333)).await;
            }
            drop(requests);
        };
        tokio::join!(checker.serve(receiver), user);
    });
    let sent = sent.lock().unwrap().clone();
    assert!(sent.len() > 30, "searches still go out: {}", sent.len());
    for (limit, period) in LIMITS {
        let hits = busiest(&sent, period);
        assert!(hits <= limit, "{hits} searches in {period} s");
    }
    let prices = &active(&handle.price_check).prices;
    let waits = matches!(prices, Prices::Failed(Failure::RateLimited { .. }));
    assert!(waits || *prices == Prices::Loading, "{prices:?}");
}

#[test]
fn clicking_search_twice_sends_one_request() {
    let (handle, core) = channels(Game::Poe1);
    let sent = Arc::default();
    let transport = Slow(Counting(Arc::clone(&sent)));
    let checker = PriceChecker::new(core.price_check, Fixed)
        .with_game(data(Game::Poe1), client(transport, Game::Poe1));
    block_on(async {
        let text = item(Game::Poe1);
        checker.check(Game::Poe1, &text, standard()).await.unwrap();
        let first = active(&handle.price_check);
        let (requests, receiver) = mpsc::channel(4);
        let search = |query: &TradeQuery| Request::Search {
            check: first.id,
            query: query.clone(),
        };
        let mut edited = first.card.query.clone();
        edited.set_base_enabled(false);
        let user = async {
            for _ in 0..3 {
                requests.send(search(&edited)).await.unwrap();
            }
            sleep(Duration::from_secs(5)).await;
            // Finished, so the same search refreshes the listings
            requests.send(search(&edited)).await.unwrap();
            sleep(Duration::from_secs(5)).await;
            drop(requests);
        };
        tokio::join!(checker.serve(receiver), user);
        let last = active(&handle.price_check);
        assert_eq!(last.search.0.checked_sub(first.search.0), Some(2));
        assert!(matches!(last.prices, Prices::Listed(_)));
    });
    assert_eq!(sent.lock().unwrap().len(), 3, "the check and two searches");
}

/// Answers a second after each request
struct Slow(Counting);

impl HttpTransport for Slow {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let response = self.0.send(request);
        sleep(Duration::from_secs(1)).await;
        response.await
    }
}
