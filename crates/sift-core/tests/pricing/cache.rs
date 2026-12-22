//! Cache hits, misses, expiry, stale-while-revalidate, deduplication and
//! cooldown
use std::{sync::Arc, time::Duration};

use sift_core::pricing::{Age, PricingError};
use sift_game::{Game, LeagueId};
use sift_pricing::Source;

use crate::{Hang, Harness, NINJA_POE1, Replay, ok, respond, runtime, until};

fn covens() -> LeagueId {
    LeagueId("Covens".to_owned())
}

#[test]
fn a_miss_fetches_and_a_hit_does_not() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        let service = harness.service(&replay).await;

        let first = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!((first.age, first.source), (Age::Fresh, Source::PoeNinja));
        let second = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(second.age, Age::Fresh);
        assert_eq!(second.value, first.value);
        assert_eq!(replay.urls(), [NINJA_POE1]);
    });
}

#[test]
fn cached_responses_survive_a_restart() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        let first = harness.service(&replay).await;
        first.price_book(Game::Poe1, &covens()).await.unwrap();
        drop(first);

        // A new service has an empty memory but reads cache.db
        harness.clock.advance(60);
        let empty = Replay::new(Vec::new());
        let second = harness.service(&empty).await;
        let book = second.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(book.age, Age::Fresh);
        assert!(book.value.estimate("Divine Orb", None).is_some());
        assert_eq!(empty.urls().len(), 0);
    });
}

#[test]
fn stale_responses_are_served_while_one_refresh_runs() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let service = harness.service(&replay).await;
        service.price_book(Game::Poe1, &covens()).await.unwrap();

        // Past the 10 minute fresh window, inside the stale window
        harness.clock.advance(11 * 60);
        let stale = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(stale.age, Age::Stale);
        // Waits for the background refresh instead of sending a second one
        let refreshed = loop {
            let book = service.price_book(Game::Poe1, &covens()).await.unwrap();
            if book.age == Age::Fresh {
                break book;
            }
            tokio::task::yield_now().await;
        };
        assert_eq!(refreshed.fetched_at, harness.clock.now());
        assert_eq!(replay.urls(), [NINJA_POE1, NINJA_POE1]);
    });
}

#[test]
fn expired_responses_are_fetched_again() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let service = harness.service(&replay).await;
        service.price_book(Game::Poe1, &covens()).await.unwrap();

        // Past fresh plus stale: a day and ten minutes
        harness.clock.advance(24 * 3600 + 10 * 60);
        let book = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(book.age, Age::Fresh);
        assert_eq!(replay.urls().len(), 2);
    });
}

#[test]
fn concurrent_requests_share_one_fetch() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        let service = Arc::new(harness.service(&replay).await);

        let tasks: Vec<_> = (0..4)
            .map(|_| {
                let service = Arc::clone(&service);
                tokio::spawn(async move { service.price_book(Game::Poe1, &covens()).await })
            })
            .collect();
        for task in tasks {
            assert_eq!(task.await.unwrap().unwrap().age, Age::Fresh);
        }
        assert_eq!(replay.urls(), [NINJA_POE1]);
    });
}

#[test]
fn failures_cool_down_and_stale_data_outlives_them() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            respond(NINJA_POE1, 503, ""),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            respond(NINJA_POE1, 500, ""),
        ]);
        let service = harness.service(&replay).await;

        let failed = service.price_book(Game::Poe1, &covens()).await;
        assert!(matches!(
            failed,
            Err(PricingError::Status { status: 503, .. })
        ));
        // Inside the one minute cooldown nothing is sent
        let cooling = service.price_book(Game::Poe1, &covens()).await;
        assert!(matches!(cooling, Err(PricingError::CoolingDown { .. })));
        assert_eq!(replay.urls().len(), 1);

        harness.clock.advance(61);
        service.price_book(Game::Poe1, &covens()).await.unwrap();

        // The refresh fails, the stale book stays available
        harness.clock.advance(11 * 60);
        assert_eq!(
            service.price_book(Game::Poe1, &covens()).await.unwrap().age,
            Age::Stale
        );
        while replay.0.remaining() > 0 {
            tokio::task::yield_now().await;
        }
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        let still = service.price_book(Game::Poe1, &covens()).await.unwrap();
        assert_eq!(still.age, Age::Stale);
        assert_eq!(replay.urls().len(), 3);
    });
}

#[test]
fn malformed_responses_are_not_cached() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            respond(NINJA_POE1, 200, "<html>challenge</html>"),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let service = harness.service(&replay).await;
        let result = service.price_book(Game::Poe1, &covens()).await;
        assert!(matches!(result, Err(PricingError::Parse(_))));
        harness.clock.advance(61);
        assert!(service.price_book(Game::Poe1, &covens()).await.is_ok());
        assert_eq!(replay.urls().len(), 2);
    });
}

#[test]
fn a_4xx_stops_background_refreshes_until_retry_is_asked() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
            respond(NINJA_POE1, 403, ""),
            ok(NINJA_POE1, "ninja-poe1-dense.json"),
        ]);
        let service = harness.service(&replay).await;
        service.price_book(Game::Poe1, &covens()).await.unwrap();

        harness.clock.advance(11 * 60);
        service.price_book(Game::Poe1, &covens()).await.unwrap();
        while replay.urls().len() < 2 {
            tokio::task::yield_now().await;
        }
        // Long past the cooldown, stale reads still send nothing
        for _ in 0..3 {
            harness.clock.advance(10 * 60);
            for _ in 0..10 {
                let book = service.price_book(Game::Poe1, &covens()).await.unwrap();
                assert_eq!(book.age, Age::Stale);
                tokio::task::yield_now().await;
            }
        }
        assert_eq!(replay.urls().len(), 2);

        service.retry_rejected();
        while service.price_book(Game::Poe1, &covens()).await.unwrap().age == Age::Stale {
            tokio::task::yield_now().await;
        }
        assert_eq!(replay.urls().len(), 3);
    });
}

#[test]
fn a_cancelled_request_frees_its_host() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        let hanging = Hang::new(replay.clone());
        let service = harness.service(&hanging).await;
        let league = covens();

        // Cancel only once the request is in flight and holds its host's slot;
        // before that, the second request would be the one that hangs
        tokio::select! {
            _ = service.price_book(Game::Poe1, &league) => {
                panic!("the first request never answers")
            }
            () = until(|| hanging.is_hung()) => {}
        }
        assert!(hanging.was_abandoned());
        // A leaked permit would keep the host discovering for 30 seconds
        let book = tokio::time::timeout(
            Duration::from_secs(5),
            service.price_book(Game::Poe1, &league),
        )
        .await
        .expect("the host is free again");
        assert!(book.is_ok());
    });
}
