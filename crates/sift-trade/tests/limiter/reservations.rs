//! Reservations held while requests are in flight, bucket changes and long
//! waits

use std::time::{Duration, SystemTime};

use sift_game::Clock;
use sift_trade::{
    Denied, HeaderError, PenaltySnapshot, PolicySnapshot, RuleSnapshot, SNAPSHOT_VERSION,
    WaitReason, WindowSnapshot,
};

use crate::{HeaderList, POLICY, SEARCH, headers, learn, limiter, policy_headers, wait_reason};

fn bucket(limits: &str, state: Option<&str>) -> HeaderList {
    let mut list = headers(&[
        ("X-Rate-Limit-Policy", POLICY),
        ("X-Rate-Limit-Rules", "Ip"),
        ("X-Rate-Limit-Ip", limits),
    ]);
    if let Some(state) = state {
        list.push(("X-Rate-Limit-Ip-State".to_owned(), state.to_owned()));
    }
    list
}

#[test]
fn a_hit_counts_from_its_response_not_from_its_send() {
    let (clock, mut limiter) = limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(discovery, 200, &bucket("1:10:60", Some("1:10:0")));
    clock.advance(Duration::from_secs(11));

    // Sent at 11 s, counted by the server at 14 s
    let permit = limiter.acquire(&SEARCH).unwrap();
    assert_eq!(limiter.acquire(&SEARCH), Err(Denied::InFlight));
    clock.advance(Duration::from_secs(3));
    let responded = clock.now();
    limiter.complete(permit, 200, &bucket("1:10:60", Some("1:10:0")));

    clock.advance(Duration::from_secs(8));
    assert_eq!(
        limiter.acquire(&SEARCH),
        Err(Denied::Wait {
            until: responded + Duration::from_secs(11),
            reason: WaitReason::Bucket
        })
    );
}

#[test]
fn an_abandoned_request_counts_from_when_it_was_abandoned() {
    let (clock, mut limiter) = limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(discovery, 200, &bucket("1:10:60", Some("1:10:0")));
    clock.advance(Duration::from_secs(11));
    let permit = limiter.acquire(&SEARCH).unwrap();
    clock.advance(Duration::from_secs(15));
    let abandoned = clock.now();
    limiter.abandon(permit);
    assert_eq!(
        limiter.acquire(&SEARCH),
        Err(Denied::Wait {
            until: abandoned + Duration::from_secs(11),
            reason: WaitReason::Bucket
        })
    );
}

#[test]
fn a_changed_period_keeps_the_slots_of_requests_in_flight() {
    let (_, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let first = limiter.acquire(&SEARCH).unwrap();
    let second = limiter.acquire(&SEARCH).unwrap();
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);

    // The first response moves the bucket to a new period and counts two
    // hits; the second request is still travelling and holds the last slot
    limiter.complete(first, 200, &bucket("3:20:60", Some("2:20:0")));

    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
    limiter.complete(second, 200, &bucket("3:20:60", Some("3:20:0")));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn a_discovery_counts_even_without_state_headers() {
    let (_, mut limiter) = limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(discovery, 200, &bucket("1:10:60", None));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn a_policy_without_buckets_is_never_learned_or_applied() {
    let (_, mut limiter) = limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    let outcome = limiter.complete(discovery, 200, &bucket("", None));
    assert_eq!(
        outcome.malformed_headers,
        Some(HeaderError::Empty("X-Rate-Limit-Ip".to_owned()))
    );
    assert_eq!(limiter.policy_of(&SEARCH), None);

    // A later response that lists no rules leaves the learned buckets alone
    let no_rules = headers(&[("X-Rate-Limit-Policy", POLICY), ("X-Rate-Limit-Rules", ",")]);
    let (clock, mut limiter) = self::limiter();
    learn(&mut limiter, &[SEARCH, SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let outcome = limiter.complete(permit, 200, &no_rules);
    assert_eq!(
        outcome.malformed_headers,
        Some(HeaderError::Empty("X-Rate-Limit-Rules".to_owned()))
    );
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
    clock.advance(Duration::from_secs(11));
    assert!(limiter.acquire(&SEARCH).is_ok());
}

#[test]
fn waits_longer_than_a_day_are_kept_whole() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let mut response = policy_headers("2:10:0");
    response.push(("Retry-After".to_owned(), "172800".to_owned()));
    limiter.complete(permit, 429, &response);
    clock.advance(Duration::from_hours(25));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Penalty);
    clock.advance(Duration::from_hours(23));
    assert!(limiter.acquire(&SEARCH).is_ok());

    let (clock, mut limiter) = self::limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(discovery, 200, &bucket("1:172800:60", Some("1:172800:0")));
    clock.advance(Duration::from_hours(25));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn an_unrepresentable_retry_after_fails_closed() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let permit = limiter.acquire(&SEARCH).unwrap();
    let mut response = policy_headers("2:10:0");
    response.push(("Retry-After".to_owned(), u64::MAX.to_string()));
    limiter.complete(permit, 429, &response);
    clock.advance(Duration::from_hours(24 * 300));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Penalty);
}

#[test]
fn requests_in_flight_at_export_count_after_a_restart() {
    let (_, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    let _first = limiter.acquire(&SEARCH).unwrap();
    let _second = limiter.acquire(&SEARCH).unwrap();
    let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    let snapshot = limiter.export(now);

    let (_, mut restarted) = self::limiter();
    restarted.restore(&snapshot, now).unwrap();
    assert_eq!(wait_reason(restarted.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn requests_in_flight_never_explain_hits_the_server_reports() {
    let (clock, mut limiter) = limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(discovery, 200, &bucket("3:10:60", Some("1:10:0")));
    clock.advance(Duration::from_secs(11));
    let first = limiter.acquire(&SEARCH).unwrap();
    let _second = limiter.acquire(&SEARCH).unwrap();

    // A browser request and the first request reach the server; the second
    // is still travelling, so one of the server's two hits is not ours
    limiter.complete(first, 200, &bucket("3:10:60", Some("2:10:0")));

    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn older_local_hits_never_mask_newer_server_hits() {
    let (clock, mut limiter) = limiter();
    let discovery = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(discovery, 200, &bucket("2:10:60", Some("1:10:0")));

    // A browser on the same address sends at 9 s and ours completes at
    // 10 s; the server has expired our 0 s hit and still holds two
    clock.advance(Duration::from_secs(10));
    let permit = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(permit, 200, &bucket("2:10:60", Some("2:10:0")));

    clock.advance(Duration::from_secs(1));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn syncing_never_moves_restored_future_hits_earlier() {
    // Wall time ran backwards between export and restore, so the restored
    // hits lie 30 to 60 s in the future
    let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    let millis = |ahead: u64| {
        let at = now + Duration::from_secs(ahead);
        u64::try_from(
            at.duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let snapshot = PenaltySnapshot {
        version: SNAPSHOT_VERSION,
        host_locked_until: None,
        endpoints: vec![("search".to_owned(), POLICY.to_owned())],
        policies: vec![PolicySnapshot {
            name: POLICY.to_owned(),
            locked_until: None,
            rules: vec![RuleSnapshot {
                name: "Ip".to_owned(),
                windows: vec![WindowSnapshot {
                    max: 5,
                    period_secs: 10,
                    restriction_secs: 60,
                    hits: [30, 40, 50, 60].map(millis).to_vec(),
                }],
            }],
        }],
    };
    let (clock, mut limiter) = limiter();
    limiter.restore(&snapshot, now).unwrap();

    // The response shrinks the bucket to 2 and reports 2 hits
    let permit = limiter.acquire(&SEARCH).unwrap();
    limiter.complete(permit, 200, &bucket("2:10:60", Some("2:10:0")));

    clock.advance(Duration::from_secs(11));
    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}

#[test]
fn a_delayed_count_never_absorbs_a_request_that_completed_after_it_was_sent() {
    let (clock, mut limiter) = limiter();
    learn(&mut limiter, &[SEARCH]);
    clock.advance(Duration::from_secs(11));
    let first = limiter.acquire(&SEARCH).unwrap();
    let second = limiter.acquire(&SEARCH).unwrap();

    // The server counts a browser hit and the first request, then the second
    // one, whose response carries no state; the first response arrives last
    // with the count from before the second request reached the server
    limiter.complete(second, 502, &headers(&[]));
    limiter.complete(first, 200, &policy_headers("2:10:0"));

    assert_eq!(wait_reason(limiter.acquire(&SEARCH)), WaitReason::Bucket);
}
