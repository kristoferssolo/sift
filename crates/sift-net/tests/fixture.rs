//! The fixture transport replays a cassette in order and refuses anything
//! else

use std::future::Future;

use sift_net::{
    FixtureError, FixtureTransport, HttpRequest, HttpTransport, Method, TransportError,
};
use tokio::runtime::Builder;

const CASSETTE: &str = include_str!("fixtures/search.json");
const SEARCH_URL: &str = "https://www.pathofexile.com/api/trade/search/Standard";
const FETCH_URL: &str = "https://www.pathofexile.com/api/trade/fetch/a1,b2?query=synthetic";

#[cfg(test)]
fn block_on<F: Future>(future: F) -> F::Output {
    Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn replays_a_cassette_in_order() {
    let transport = FixtureTransport::from_json(CASSETTE).unwrap();
    let search =
        HttpRequest::post(SEARCH_URL, r#"{"query":{}}"#).header("Content-Type", "application/json");

    let first = block_on(transport.send(search.clone())).unwrap();
    assert_eq!(first.status, 200);
    assert_eq!(
        first.header("x-rate-limit-policy"),
        Some("trade-search-request-limit")
    );
    assert!(first.body.starts_with(br#"{"id":"synthetic""#));

    let second = block_on(transport.send(HttpRequest::get(FETCH_URL))).unwrap();
    assert_eq!(second.status, 429);
    assert_eq!(second.header("Retry-After"), Some("60"));
    assert_eq!(second.body, b"");

    assert_eq!(transport.remaining(), 0);
    let received = transport.received();
    assert_eq!(received.len(), 2);
    assert_eq!(received[0], search);
    assert_eq!(received[1].method, Method::Get);
}

#[test]
fn a_request_that_does_not_match_the_recording_fails() {
    let transport = FixtureTransport::from_json(CASSETTE).unwrap();
    let result = block_on(transport.send(HttpRequest::get(SEARCH_URL)));
    match result {
        Err(TransportError::Fixture(FixtureError::Mismatch { expected, actual })) => {
            assert_eq!(expected, format!("POST {SEARCH_URL}"));
            assert_eq!(actual, format!("GET {SEARCH_URL}"));
        }
        other => panic!("expected a mismatch, got {other:?}"),
    }
}

#[test]
fn an_exhausted_cassette_fails() {
    let transport = FixtureTransport::default();
    let result = block_on(transport.send(HttpRequest::get(SEARCH_URL)));
    assert!(matches!(
        result,
        Err(TransportError::Fixture(FixtureError::Exhausted { .. }))
    ));
    assert_eq!(transport.received().len(), 1);
}

#[test]
fn browser_headers_are_refused_like_the_real_transport() {
    let transport = FixtureTransport::from_json(CASSETTE).unwrap();
    let request = HttpRequest::post(SEARCH_URL, "{}").header("Referer", "https://x.test");
    let result = block_on(transport.send(request));
    assert!(matches!(result, Err(TransportError::ForbiddenHeader(name)) if name == "Referer"));
    assert_eq!(transport.remaining(), 2);
}

#[test]
fn invalid_cassettes_are_rejected() {
    assert!(matches!(
        FixtureTransport::from_json(r#"{"interactions":[{"request":{}}]}"#),
        Err(FixtureError::Cassette(_))
    ));
}
