//! Paging from a first page shorter than a fetch can be
use std::{
    future::{Future, ready},
    sync::{Arc, Mutex},
    time::Duration,
};

use sift_core::{
    channels,
    price_check::{PriceChecker, Request},
};
use sift_game::Game;
use sift_net::{
    ClientConfig, HttpRequest, HttpResponse, HttpTransport, TokioClock, TradeClient, TransportError,
};
use sift_trade::{RateLimiter, TradeApi};
use tokio::sync::mpsc;

use crate::{Fixed, active, block_on, data, item, standard};

const SOLD: &str = r#"["a0","a1","a2","a3","a4","a5","a6"]"#;

/// Finds seven listings that all sell, and records the path of each fetch
struct Sold(Arc<Mutex<Vec<String>>>);

impl HttpTransport for Sold {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let found = format!(r#"{{"id":"q","total":7,"result":{SOLD}}}"#);
        let body = request
            .body
            .map_or_else(|| r#"{"result":[]}"#.to_owned(), |_| found);
        self.0.lock().unwrap().push(request.url);
        ready(Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: body.into_bytes(),
        }))
    }
}

#[test]
fn a_short_first_page_skips_no_listing() {
    let (handle, core) = channels(Game::Poe1);
    let urls = Arc::default();
    let (transport, api) = (Sold(Arc::clone(&urls)), TradeApi::new(Game::Poe1));
    let config = ClientConfig {
        fetch: 5,
        ..ClientConfig::default()
    };
    let client = TradeClient::with_config(transport, api, RateLimiter::new(TokioClock), config);
    let checker = PriceChecker::new(core.price_check, Fixed).with_game(data(Game::Poe1), client);
    block_on(async {
        let text = item(Game::Poe1);
        checker.check(Game::Poe1, &text, standard()).await.unwrap();
        let (requests, receiver) = mpsc::channel(1);
        let search = active(&handle.price_check).search;
        requests.send(Request::More(search)).await.unwrap();
        let served = tokio::time::timeout(Duration::from_secs(5), checker.serve(receiver));
        assert!(served.await.is_err(), "serves while a sender lives");
    });
    let urls = urls.lock().unwrap().clone();
    assert!(urls[1].contains("/a0,a1,a2,a3,a4?"), "{urls:?}");
    assert!(urls[2].contains("/a5,a6?"), "{urls:?}");
}
