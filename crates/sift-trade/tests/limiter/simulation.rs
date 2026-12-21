//! Deterministic simulation: many requests through the limiter against the
//! simulated server, with request and response latency, never exceed a bucket

use std::time::Duration;

use sift_trade::Endpoint;

use crate::{Bucket, EXCHANGE, FETCH, Rng, SEARCH, Server, ServerPolicy, ServerRule, run};

fn shared_search_policy() -> ServerPolicy {
    ServerPolicy {
        name: "trade-search-request-limit".to_owned(),
        rules: vec![
            ServerRule {
                name: "Ip".to_owned(),
                buckets: vec![Bucket::new(5, 10, 60), Bucket::new(15, 60, 300)],
            },
            ServerRule {
                name: "Account".to_owned(),
                buckets: vec![Bucket::new(3, 5, 60)],
            },
        ],
    }
}

fn fetch_policy() -> ServerPolicy {
    ServerPolicy {
        name: "trade-fetch-request-limit".to_owned(),
        rules: vec![ServerRule {
            name: "Ip".to_owned(),
            buckets: vec![Bucket::new(12, 4, 60), Bucket::new(16, 12, 60)],
        }],
    }
}

#[test]
fn many_requests_never_exceed_any_advertised_bucket() {
    let server = Server::new(
        vec![shared_search_policy(), fetch_policy()],
        vec![(SEARCH, 0), (EXCHANGE, 0), (FETCH, 1)],
    );
    let mut rng = Rng::new(7);
    let requests: Vec<Endpoint> = (0..600)
        .map(|_| match rng.below(4) {
            0 => SEARCH,
            1 => EXCHANGE,
            _ => FETCH,
        })
        .collect();
    let searches = requests.iter().filter(|e| **e != FETCH).count();

    let report = run(server, requests, 4, 42);

    assert_eq!(report.server.violations, 0);
    assert_eq!(report.completed, 600);
    assert_eq!(report.server.served, vec![searches, 600 - searches]);
    assert_eq!(
        report.limiter.policy_of(&SEARCH),
        report.limiter.policy_of(&EXCHANGE)
    );
    assert_eq!(
        report.limiter.policy_of(&FETCH),
        Some("trade-fetch-request-limit")
    );
    // The tightest shared bucket allows 15 searches per 60 s, so the run
    // cannot be faster than that. Every hit the server reports is assumed
    // fresh, because its count cannot tell our hits from a browser's, so the
    // buckets drain in bursts; a working limiter still stays within 3 times
    // the floor
    let floor = Duration::from_secs(u64::try_from(searches / 15).unwrap() * 60);
    assert!(report.elapsed >= floor, "{:?} < {floor:?}", report.elapsed);
    assert!(report.elapsed <= floor * 3, "{:?}", report.elapsed);
}

#[test]
fn two_endpoints_on_one_policy_share_its_buckets() {
    // Alone, each endpoint stays under the bucket. Together they would
    // exceed it if the limiter kept state per endpoint
    let server = Server::new(
        vec![ServerPolicy {
            name: "shared".to_owned(),
            rules: vec![ServerRule {
                name: "Ip".to_owned(),
                buckets: vec![Bucket::new(2, 10, 60)],
            }],
        }],
        vec![(SEARCH, 0), (EXCHANGE, 0)],
    );
    let requests = [SEARCH, EXCHANGE].into_iter().cycle().take(40).collect();

    let report = run(server, requests, 8, 3);

    assert_eq!(report.server.violations, 0);
    assert_eq!(report.server.served, vec![40]);
    assert_eq!(report.limiter.policy_of(&EXCHANGE), Some("shared"));
}
