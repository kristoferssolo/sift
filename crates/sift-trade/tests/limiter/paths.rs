//! Discovery, 429, penalty and snapshot paths

use std::time::{Duration, SystemTime};

use sift_game::Clock;
use sift_trade::{
    Completion, Denied, HeaderError, PenaltySnapshot, RestoreError, SNAPSHOT_VERSION, Throttle,
    WaitReason,
};

use crate::{
    EXCHANGE, FETCH, POLICY, SEARCH, headers, learn, limiter, policy_headers, wait_reason,
};

#[test]
fn one_discovery_request_is_in_flight_until_a_policy_is_known() {
    let (_, mut limiter) = limiter();
    let permit = limiter.acquire(&SEARCH).unwrap();
    assert_eq!(limiter.acquire(&SEARCH), Err(Denied::Discovering));
    assert_eq!(limiter.acquire(&FETCH), Err(Denied::Discovering));

    limiter.complete(permit, 200, &policy_headers("1:10:0"));

    assert_eq!(limiter.policy_of(&SEARCH), Some(POLICY));
    // A mapped endpoint may overlap with the next discovery, which also
    // counts against the known policy
    let mapped = limiter.acquire(&SEARCH).unwrap();
    let discovery = limiter.acquire(&FETCH).unwrap();
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
    limiter.abandon(mapped);
    limiter.abandon(discovery);
}

#[test]
fn a_discovery_reserves_a_slot_in_every_known_policy() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH, SEARCH, SEARCH]);
    // The search bucket is full, and fetch might turn out to share it
    assert_eq!(wait_reason(limiter.acquire(&FETCH)), WaitReason::Bucket);
    clock.advance(Duration::from_secs(11));
    let discovery = limiter.acquire(&FETCH).unwrap();
    limiter.complete(discovery, 200, &policy_headers("1:10:0"));
    assert_eq!(limiter.policy_of(&FETCH), Some(POLICY));
}

#[test]
fn a_discovery_without_a_policy_backs_off_before_the_next() {
    let (clock, mut limiter) = limiter();
    let permit = limiter.acquire(&SEARCH).unwrap();
    let outcome = limiter.complete(permit, 503, &headers(&[]));
    assert_eq!(outcome.completion, Completion::ServerError { status: 503 });
    assert!(outcome.completion.allows_automatic_retry());
    assert_eq!(
        wait_reason(limiter.acquire(&SEARCH)),
        WaitReason::DiscoveryBackoff
    );
    clock.advance(Duration::from_secs(5));
    let permit = limiter.acquire(&SEARCH).unwrap();
    limiter.abandon(permit);
    assert_eq!(
        wait_reason(limiter.acquire(&EXCHANGE)),
        WaitReason::DiscoveryBackoff
    );
}

#[test]
fn a_ggg_429_locks_every_endpoint_of_the_policy_until_retry_after() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH, EXCHANGE]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let mut response = policy_headers("4:10:0");
    response.push(("Retry-After".to_owned(), "60".to_owned()));

    let outcome = limiter.complete(permit, 429, &response);

    let Completion::Throttled(Throttle::RateLimited { until }) = outcome.completion else {
        panic!("expected a GGG rate limit, got {outcome:?}");
    };
    assert_eq!(until, clock.now() + Duration::from_secs(60));
    assert!(!outcome.completion.allows_automatic_retry());
    assert_eq!(
        limiter.acquire(&EXCHANGE),
        Err(Denied::Wait {
            until,
            reason: WaitReason::Penalty
        })
    );
    clock.advance(Duration::from_secs(60));
    assert!(limiter.acquire(&EXCHANGE).is_ok());
}

#[test]
fn a_ggg_429_without_retry_after_uses_the_active_or_advertised_penalty() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let outcome = limiter.complete(permit, 429, &policy_headers("3:10:120"));
    assert_eq!(
        outcome.completion,
        Completion::Throttled(Throttle::RateLimited {
            until: clock.now() + Duration::from_secs(120)
        })
    );

    let (clock, mut limiter) = self::limiter();
    learn(&mut limiter, &[SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    // The bucket is full but no penalty is stated: its 60 s restriction applies
    let outcome = limiter.complete(permit, 429, &policy_headers("3:10:0"));
    assert_eq!(
        outcome.completion,
        Completion::Throttled(Throttle::RateLimited {
            until: clock.now() + Duration::from_secs(60)
        })
    );
}

#[test]
fn an_active_restriction_on_a_success_still_locks_the_policy() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(permit, 200, &policy_headers("2:10:30"));
    assert_eq!(
        limiter.acquire(&SEARCH),
        Err(Denied::Wait {
            until: clock.now() + Duration::from_secs(30),
            reason: WaitReason::Penalty
        })
    );
}

#[test]
fn a_cloudflare_challenge_stops_all_traffic_until_resolved() {
    for response in [
        headers(&[("cf-mitigated", "challenge"), ("Retry-After", "5")]),
        headers(&[]),
    ] {
        let (clock, mut limiter) = limiter();
        learn(&mut limiter, &[SEARCH]);
        let permit = limiter.acquire(&SEARCH).unwrap();
        let outcome = limiter.complete(permit, 429, &response);
        assert_eq!(
            outcome.completion,
            Completion::Throttled(Throttle::Challenge)
        );
        clock.advance(Duration::from_secs(3600));
        assert_eq!(limiter.acquire(&SEARCH), Err(Denied::Challenged));
        assert_eq!(limiter.acquire(&FETCH), Err(Denied::Challenged));
        limiter.resolve_challenge();
        assert!(limiter.acquire(&SEARCH).is_ok());
    }
}

#[test]
fn an_edge_block_locks_the_whole_host() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let outcome = limiter.complete(permit, 429, &headers(&[("Retry-After", "30")]));
    let until = clock.now() + Duration::from_secs(30);
    assert_eq!(
        outcome.completion,
        Completion::Throttled(Throttle::EdgeBlock { until })
    );
    for endpoint in [SEARCH, FETCH] {
        assert_eq!(
            limiter.acquire(&endpoint),
            Err(Denied::Wait {
                until,
                reason: WaitReason::EdgeBlock
            })
        );
    }
}

#[test]
fn client_errors_never_allow_an_automatic_retry() {
    for status in [400, 401, 403, 404, 429] {
        let (_, mut limiter) = limiter();
        let permit = limiter.acquire(&SEARCH).unwrap();
        let outcome = limiter.complete(permit, status, &policy_headers("1:10:0"));
        assert!(!outcome.completion.allows_automatic_retry(), "{status}");
        if status != 429 {
            assert_eq!(outcome.completion, Completion::Rejected { status });
        }
    }
}

#[test]
fn malformed_headers_are_reported_and_leave_the_endpoint_unmapped() {
    let (_, mut limiter) = limiter();
    let permit = limiter.acquire(&SEARCH).unwrap();
    let response = headers(&[
        ("X-Rate-Limit-Policy", POLICY),
        ("X-Rate-Limit-Rules", "Ip"),
        ("X-Rate-Limit-Ip", "3:ten:60"),
    ]);
    let outcome = limiter.complete(permit, 200, &response);
    assert_eq!(outcome.completion, Completion::Success);
    assert_eq!(
        outcome.malformed_headers,
        Some(HeaderError::MalformedTriple("3:ten:60".to_owned()))
    );
    assert_eq!(limiter.policy_of(&SEARCH), None);
}

#[test]
fn penalties_and_hits_survive_a_restart() {
    let (_, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH, EXCHANGE]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let mut response = policy_headers("3:10:0");
    response.push(("Retry-After".to_owned(), "120".to_owned()));
    limiter.complete(permit, 429, &response);
    let saved_at = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    let json = serde_json::to_string(&limiter.export(saved_at)).unwrap();

    // A new process: a different instant base, 20 s of wall time later
    let (restarted_clock, mut restarted) = self::limiter();
    restarted_clock.advance(Duration::from_secs(5000));
    let snapshot: PenaltySnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(snapshot.version, SNAPSHOT_VERSION);
    restarted
        .restore(&snapshot, saved_at + Duration::from_secs(20))
        .unwrap();

    assert_eq!(restarted.policy_of(&EXCHANGE), Some(POLICY));
    let expected = restarted_clock.now() + Duration::from_secs(100);
    assert_eq!(
        restarted.acquire(&EXCHANGE),
        Err(Denied::Wait {
            until: expected,
            reason: WaitReason::Penalty
        })
    );
    restarted_clock.advance(Duration::from_secs(100));
    assert!(restarted.acquire(&SEARCH).is_ok());
}

#[test]
fn restored_hits_keep_a_bucket_full() {
    let (_, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH, SEARCH, SEARCH]);
    let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    let snapshot = limiter.export(now);

    let (_, mut restarted) = self::limiter();
    restarted
        .restore(&snapshot, now + Duration::from_secs(2))
        .unwrap();
    assert_eq!(wait_reason(restarted.acquire(&SEARCH)), WaitReason::Bucket);

    let (_, mut later) = self::limiter();
    later
        .restore(&snapshot, now + Duration::from_secs(11))
        .unwrap();
    assert!(later.acquire(&SEARCH).is_ok());
}

#[test]
fn snapshots_from_another_version_are_refused() {
    let (_, mut limiter) = limiter();
    let snapshot = PenaltySnapshot {
        version: SNAPSHOT_VERSION + 1,
        ..PenaltySnapshot::default()
    };
    assert_eq!(
        limiter.restore(&snapshot, SystemTime::now()),
        Err(RestoreError::UnsupportedVersion {
            found: SNAPSHOT_VERSION + 1,
            supported: SNAPSHOT_VERSION
        })
    );
}

#[test]
fn restore_drops_endpoints_whose_policy_is_missing() {
    let (_, mut limiter) = limiter();
    let snapshot = PenaltySnapshot {
        version: SNAPSHOT_VERSION,
        endpoints: vec![("search".to_owned(), POLICY.to_owned())],
        ..PenaltySnapshot::default()
    };
    limiter.restore(&snapshot, SystemTime::now()).unwrap();
    assert_eq!(limiter.policy_of(&SEARCH), None);
}
