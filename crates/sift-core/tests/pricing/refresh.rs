//! The refresher on the test's runtime: scheduling by freshness, cooldowns,
//! 4xx holds, rate limits, idleness and cancellation
//!
//! The [`TestClock`](crate::TestClock) records each sleep the refresher
//! starts and wakes it only when the test moves the clock, so every cycle is
//! observable and nothing depends on real time passing.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use sift_core::pricing::{Age, PricingService, Refresher};
use sift_game::{Game, LeagueId};
use sift_net::{HttpTransport, Interaction};
use sift_pricing::{CHAOS_ORB, DIVINE_ORB, Price, Source};
use tokio::runtime::Handle;

use crate::{
    EXCHANGE_POE1_15, EXCHANGE_POE1_16, Hang, Harness, LEAGUES_POE1, LEAGUES_POE2, NINJA_POE1, NOW,
    Replay, TestClock, names, ok, respond, runtime, until,
};

const MINUTE: u64 = 60;
const HOUR: u64 = 3600;

fn covens() -> LeagueId {
    LeagueId("Covens".to_owned())
}

fn wraeclast() -> LeagueId {
    LeagueId("Conquerors of Wraeclast".to_owned())
}

fn ninja_poe2(category: &str) -> String {
    format!(
        "https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Conquerors%20of%20Wraeclast&type={category}"
    )
}

/// `interaction` with GGG rate-limit headers for one rule of the
/// `trade-data-leagues` policy
fn limited(mut interaction: Interaction, rule: &str, state: &str) -> Interaction {
    interaction.response.headers.extend(
        [
            ("X-Rate-Limit-Policy", "trade-data-leagues"),
            ("X-Rate-Limit-Rules", "Ip"),
            ("X-Rate-Limit-Ip", rule),
            ("X-Rate-Limit-Ip-State", state),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned())),
    );
    interaction
}

async fn start<T: HttpTransport + Clone + 'static>(
    harness: &Harness,
    transport: &T,
) -> (Arc<PricingService<T, TestClock>>, Refresher) {
    let service = Arc::new(harness.service(transport).await);
    let refresher = service.start(&Handle::current());
    (service, refresher)
}

#[test]
fn feeds_are_refreshed_when_they_leave_the_fresh_window() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let (service, refresher) = start(&harness, &replay).await;
        refresher.watch(Game::Poe1, covens());

        // poe.ninja is fresh for 10 minutes, the league list for an hour
        let due = harness.clock.sleeping(1).await;
        assert_eq!(due, NOW + 10 * MINUTE);
        assert_eq!(replay.urls(), [LEAGUES_POE1, NINJA_POE1]);

        // Reads are served from memory, credited to poe.ninja
        let price = service
            .item_price(Game::Poe1, &covens(), "Divine Orb", None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*price.value, Price::new(235.0, CHAOS_ORB));
        assert_eq!((price.source, price.age), (Source::PoeNinja, Age::Fresh));
        let missing = service
            .item_price(Game::Poe1, &covens(), "Mirror of Kalandra's Cousin", None)
            .await
            .unwrap();
        assert!(missing.is_none());
        assert_eq!(replay.urls().len(), 2);

        harness.clock.advance_to(due);
        assert_eq!(harness.clock.sleeping(2).await, NOW + 20 * MINUTE);
        assert_eq!(replay.urls(), [LEAGUES_POE1, NINJA_POE1, NINJA_POE1]);

        // A late wake-up, as after a suspend, renews everything that is due
        harness.clock.advance_to(NOW + HOUR);
        assert_eq!(harness.clock.sleeping(3).await, NOW + HOUR + 10 * MINUTE);
        assert_eq!(replay.urls().len(), 5);
        assert_eq!(replay.0.remaining(), 0);
    });
}

#[test]
fn fresh_cached_feeds_send_nothing_after_a_restart() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let first = harness.service(&replay).await;
        first.leagues(Game::Poe1).await.unwrap();
        first.price_book(Game::Poe1, &covens()).await.unwrap();
        drop(first);

        harness.clock.advance(5 * MINUTE);
        let empty = Replay::new(Vec::new());
        let (_service, refresher) = start(&harness, &empty).await;
        refresher.watch(Game::Poe1, covens());
        assert_eq!(harness.clock.sleeping(1).await, NOW + 10 * MINUTE);
        assert_eq!(empty.urls(), Vec::<String>::new());
    });
}

#[test]
fn a_failed_feed_is_not_tried_again_within_its_fresh_window() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            respond(LEAGUES_POE1, 503, ""),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(LEAGUES_POE1, "leagues-poe1.json"),
        ]);
        let (service, refresher) = start(&harness, &replay).await;
        refresher.watch(Game::Poe1, covens());

        // The league list failed; poe.ninja is due first
        let due = harness.clock.sleeping(1).await;
        assert_eq!(due, NOW + 10 * MINUTE);
        // Its cycle leaves the failed list alone: scheduled attempts stay a
        // fresh window (an hour) apart, past its one minute cooldown
        harness.clock.advance_to(due);
        assert_eq!(harness.clock.sleeping(2).await, NOW + 20 * MINUTE);
        assert_eq!(replay.urls(), [LEAGUES_POE1, NINJA_POE1, NINJA_POE1]);

        // A read the user starts still retries after the cooldown
        assert!(service.leagues(Game::Poe1).await.is_ok());
        assert_eq!(replay.0.remaining(), 0);
    });
}

#[test]
fn a_4xx_stops_scheduled_refreshes_until_the_user_retries() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            respond(NINJA_POE1, 403, ""),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let (service, refresher) = start(&harness, &replay).await;
        refresher.watch(Game::Poe1, covens());

        // Only the league list is scheduled; the rejected feed waits
        assert_eq!(harness.clock.sleeping(1).await, NOW + HOUR);
        harness.clock.advance(30 * MINUTE);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(harness.clock.sleeps().len(), 1);
        assert_eq!(replay.urls().len(), 2);

        service.retry_rejected();
        refresher.refresh_now();
        assert_eq!(harness.clock.sleeping(2).await, NOW + 40 * MINUTE);
        assert_eq!(replay.urls(), [LEAGUES_POE1, NINJA_POE1, NINJA_POE1]);
    });
}

#[test]
fn a_429_holds_the_feed_and_its_penalty_defers_the_retry() {
    runtime().block_on(async {
        let harness = Harness::new();
        let throttled = limited(respond(LEAGUES_POE1, 429, ""), "10:60:120", "11:60:120");
        let replay = Replay::new(vec![
            throttled,
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let (service, refresher) = start(&harness, &replay).await;
        refresher.watch(Game::Poe1, covens());

        // The league list is never asked again on its own
        let due = harness.clock.sleeping(1).await;
        assert_eq!(due, NOW + 10 * MINUTE);
        harness.clock.advance_to(due);
        harness.clock.sleeping(2).await;
        assert_eq!(replay.urls(), [LEAGUES_POE1, NINJA_POE1, NINJA_POE1]);

        // Retrying while the policy is restricted sends nothing and waits
        // for the restriction to end instead of polling
        service.retry_rejected();
        refresher.refresh_now();
        let due = harness.clock.sleeping(3).await;
        let now = harness.clock.now();
        assert!(
            (now + 100..=now + 125).contains(&due),
            "{due} is not when the restriction ends"
        );
        assert_eq!(replay.urls().len(), 3);
    });
}

#[test]
fn a_full_bucket_defers_the_request_instead_of_sending_it() {
    runtime().block_on(async {
        let harness = Harness::new();
        // One league list request per two minutes, already used
        let replay = Replay::new(vec![
            limited(ok(LEAGUES_POE1, "leagues-poe1.json"), "1:120:60", "1:120:0"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(&ninja_poe2("Currency"), "ninja-poe2-currency.json"),
            ok(&ninja_poe2("Essences"), "ninja-poe2-essences.json"),
            ok(&ninja_poe2("Runes"), "ninja-poe2-runes.json"),
        ]);
        let (_service, refresher) = start(&harness, &replay).await;
        let started = Instant::now();
        refresher.watch(Game::Poe1, covens());
        refresher.watch(Game::Poe2, wraeclast());

        let due = harness.clock.sleeping(1).await;
        // The bucket drains in real time while the test clock stands still
        let earliest = NOW + 2 * MINUTE - started.elapsed().as_secs();
        assert!(
            (earliest..=NOW + 2 * MINUTE + 1).contains(&due),
            "{due} is not when the bucket frees"
        );
        assert!(!replay.urls().iter().any(|url| url == LEAGUES_POE2));
        assert_eq!(replay.0.remaining(), 0);
    });
}

#[test]
fn the_exchange_waits_for_the_next_hour_boundary() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(EXCHANGE_POE1_15, "exchange-poe1-1797865200.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            // At 17:00 the 16:00 hour is not published yet
            ok(EXCHANGE_POE1_16, "exchange-poe1-1797868800.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let service = Arc::new(
            harness
                .service(&replay)
                .await
                .with_item_names(Game::Poe1, names(Game::Poe1)),
        );
        let refresher = service.start(&Handle::current());
        refresher.watch(Game::Poe1, covens());
        harness.clock.sleeping(1).await;
        assert_eq!(replay.urls().len(), 3);

        let five_pm = NOW + 40 * MINUTE;
        harness.clock.advance_to(five_pm);
        assert_eq!(harness.clock.sleeping(2).await, five_pm + 10 * MINUTE);
        assert_eq!(replay.urls().len(), 5);
        // The 15:00 rates stay in use without another request
        let rates = service.exchange_rates(Game::Poe1, &covens()).await.unwrap();
        assert!(rates.value.value(DIVINE_ORB).is_some());

        // GGG asks for no new request before 18:00
        harness.clock.advance_to(five_pm + 10 * MINUTE);
        harness.clock.sleeping(3).await;
        assert_eq!(replay.urls().last().map(String::as_str), Some(NINJA_POE1));
        assert_eq!(replay.0.remaining(), 0);
    });
}

#[test]
fn a_cold_start_after_the_stream_ended_requests_no_other_hour() {
    runtime().block_on(async {
        let harness = Harness::new();
        // 17:10, nothing cached, and the 16:00 hour is not published yet
        let ten_past_five = NOW + 50 * MINUTE;
        harness.clock.advance_to(ten_past_five);
        let replay = Replay::new(vec![
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(EXCHANGE_POE1_16, "exchange-poe1-1797868800.json"),
        ]);
        let service = Arc::new(
            harness
                .service(&replay)
                .await
                .with_item_names(Game::Poe1, names(Game::Poe1)),
        );
        let refresher = service.start(&Handle::current());
        refresher.watch(Game::Poe1, covens());
        assert_eq!(harness.clock.sleeping(1).await, ten_past_five + 10 * MINUTE);

        // The 15:00 hour is never requested; poe.ninja rates stand in until
        // 18:00
        let rates = service.currency_rates(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(rates.source, Source::PoeNinja);
        assert_eq!(replay.urls(), [LEAGUES_POE1, NINJA_POE1, EXCHANGE_POE1_16]);
    });
}

#[test]
fn an_idle_refresher_never_wakes() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            respond(LEAGUES_POE1, 403, ""),
            respond(NINJA_POE1, 403, ""),
        ]);
        let (_service, refresher) = start(&harness, &replay).await;

        // Nothing watched: no cycle and no timer
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(harness.clock.sleeps(), Vec::<u64>::new());
        assert_eq!(replay.urls(), Vec::<String>::new());

        // Every feed held after a 4xx: no timer either
        refresher.watch(Game::Poe1, covens());
        until(|| replay.urls().len() == 2).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(harness.clock.sleeps(), Vec::<u64>::new());
    });
}

#[test]
fn dropping_the_refresher_abandons_its_request() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(LEAGUES_POE1, "leagues-poe1.json")]);
        let hang = Hang::new(replay.clone());
        let (service, refresher) = start(&harness, &hang).await;
        refresher.watch(Game::Poe1, covens());
        until(|| hang.is_hung()).await;

        drop(refresher);
        until(|| hang.was_abandoned()).await;
        // The abandoned request gave its host's slot back
        let leagues = tokio::time::timeout(Duration::from_secs(5), service.leagues(Game::Poe1))
            .await
            .expect("the host is free again");
        assert!(leagues.is_ok());
        assert_eq!(replay.urls(), [LEAGUES_POE1]);
    });
}

#[test]
fn shutdown_stops_background_revalidation() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        let first = harness.service(&replay).await;
        first.price_book(Game::Poe1, &covens()).await.unwrap();
        drop(first);

        harness.clock.advance(11 * MINUTE);
        let empty = Replay::new(Vec::new());
        let hang = Hang::new(empty.clone());
        let (service, refresher) = start(&harness, &hang).await;
        // A stale read starts a revalidation, which hangs
        let stale = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(stale.age, Age::Stale);
        until(|| hang.is_hung()).await;

        tokio::time::timeout(Duration::from_secs(5), refresher.shutdown())
            .await
            .expect("shutdown finishes");
        until(|| hang.was_abandoned()).await;
        // Stale reads after shutdown start no new revalidation
        let stale = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(stale.age, Age::Stale);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(empty.urls(), Vec::<String>::new());
    });
}

#[test]
fn a_restart_still_stops_an_earlier_revalidation() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        let first = harness.service(&replay).await;
        first.price_book(Game::Poe1, &covens()).await.unwrap();
        drop(first);

        harness.clock.advance(11 * MINUTE);
        let hang = Hang::new(Replay::new(Vec::new()));
        let (service, refresher) = start(&harness, &hang).await;
        service.price_book(Game::Poe1, &covens()).await.unwrap();
        until(|| hang.is_hung()).await;

        // Stop and start again before the revalidation task runs
        drop(refresher);
        let _restarted = service.start(&Handle::current());
        until(|| hang.was_abandoned()).await;
    });
}
