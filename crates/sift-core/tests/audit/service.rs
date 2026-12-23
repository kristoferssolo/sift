//! When the audit works, waits and gives up

use super::*;

/// Longer than any poll or refresh
const DAY: Duration = Duration::from_hours(24);

#[test]
fn nothing_runs_until_the_audit_shows() {
    run(async {
        let mut bench = Bench::start(Game::Poe1, &filter(Game::Poe1), Some(book(Game::Poe1)));
        tokio::time::sleep(DAY).await;
        assert_eq!(bench.prices.calls(), 0);
        assert_eq!(bench.now().status, Status::NoFilter);

        bench.show(true);
        let shown = bench.audit().await;
        assert_eq!(bench.prices.calls(), 1);
        bench.show(false);
        tokio::time::sleep(DAY).await;
        assert_eq!(bench.prices.calls(), 1);

        // Prices from yesterday are not shown while new ones are on their way
        bench.prices.open.send_replace(false);
        bench.show(true);
        bench.until(|audit| audit.status == Status::Loading).await;
        bench.prices.open.send_replace(true);
        assert!(bench.audit().await.fetched_at > shown.fetched_at);
    });
}

#[test]
fn coming_back_soon_keeps_the_list() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        *bench.prices.fetched_at.lock().unwrap() = Some(audit.fetched_at);
        bench.show(false);
        tokio::time::sleep(Duration::from_secs(60)).await;
        bench.show(true);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(bench.prices.calls(), 2);
        assert!(
            Arc::ptr_eq(&bench.audit().await, &audit),
            "nothing is compared again"
        );
    });
}

#[test]
fn the_list_follows_the_prices_while_it_shows() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe2).await;
        let fresh = NinjaFeed::FRESH.as_secs();
        for round in 1..=3_u64 {
            let newer = audit.fetched_at + round * fresh;
            let state = bench
                .until(|state| list(state).is_some_and(|list| list.fetched_at >= newer))
                .await;
            assert!(list(&state).unwrap().fetched_at <= newer + 5 * round);
        }
        assert_eq!(bench.prices.calls(), 4, "one look for each refresh");
    });
}

#[test]
fn stale_prices_suggest_nothing_until_newer_ones_come() {
    run(async {
        let mut bench = Bench::start(Game::Poe1, &filter(Game::Poe1), Some(book(Game::Poe1)));
        let old = START - 3600;
        *bench.prices.fetched_at.lock().unwrap() = Some(old);
        bench.show(true);
        bench
            .until(|audit| audit.status == Status::Stale(old))
            .await;
        let calls = bench.prices.calls();
        tokio::time::sleep(Duration::from_hours(1)).await;
        assert!(bench.prices.calls() - calls <= 60, "it looks once a minute");
        assert_eq!(bench.now().status, Status::Stale(old));
        *bench.prices.fetched_at.lock().unwrap() = None;
        bench.audit().await;
    });
}

#[test]
fn a_list_goes_when_its_prices_are_not_replaced() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        *bench.prices.fetched_at.lock().unwrap() = Some(audit.fetched_at);
        let state = bench.until(|state| list(state).is_none()).await;
        assert_eq!(state.status, Status::Stale(audit.fetched_at));
        // The view may still hold the old list
        let state = bench.apply(&audit, "divination", &["The Patient"]).await;
        assert_eq!(state.notice, Some(sift_core::audit::Notice::Outdated));
        let age = bench.prices.clock.unix_now() - audit.fetched_at;
        assert!(age < NinjaFeed::FRESH.as_secs() + 30, "{age}");
    });
}

#[test]
fn a_failure_waits_for_the_user() {
    run(async {
        let mut bench = Bench::start(Game::Poe1, &filter(Game::Poe1), None);
        bench.show(true);
        bench.until(|audit| audit.status == Status::Failed).await;
        tokio::time::sleep(DAY).await;
        assert_eq!(bench.prices.calls(), 1);
        bench.prices.set(Some(book(Game::Poe1)));
        bench.send(Request::Retry(Game::Poe1)).await;
        bench.audit().await;
        assert_eq!(bench.prices.retries.load(Ordering::Relaxed), 1);
    });
}

#[test]
fn a_missing_filter_has_no_audit() {
    run(async {
        let game = Game::Poe1;
        let mut bench = Bench::start(game, "", Some(book(game)));
        bench.show(true);
        let audit = bench.audit().await;
        assert_eq!(audit.categories, []);
        fs::remove_file(bench.path()).unwrap();
        fs::create_dir(bench.path()).unwrap();
        // The edits stay open while the file cannot be read
        bench.edit(FilterAction::Reload);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(list(&bench.now()).is_some());

        // The other game has no filter at all
        bench.game = Game::Poe2;
        bench.show(true);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(bench.now().status, Status::NoFilter);
    });
}

#[test]
fn a_newer_filter_replaces_a_comparison_under_way() {
    run(async {
        let (mut bench, before) = Bench::ready(Game::Poe1).await;
        bench.prices.open.send_replace(false);
        bench.edit(FilterAction::Reload);
        bench.until(|audit| audit.busy).await;
        // The old list stays on screen while the new one is made
        assert!(Arc::ptr_eq(&list(&bench.now()).unwrap(), &before));
        for _ in 0..5 {
            bench.edit(FilterAction::Reload);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut updates = bench.core.audit.clone();
        updates.borrow_and_update();
        bench.prices.open.send_replace(true);
        let after = bench.audit().await;
        assert!(!Arc::ptr_eq(&after, &before));
        updates.borrow_and_update();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(
            !updates.has_changed().unwrap(),
            "only the newest one is published"
        );
    });
}

#[test]
fn closing_the_tab_stops_the_request_for_prices() {
    run(async {
        let mut bench = Bench::start(Game::Poe1, &filter(Game::Poe1), Some(book(Game::Poe1)));
        bench.prices.open.send_replace(false);
        bench.show(true);
        bench.until(|audit| audit.status == Status::Loading).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        // Edits while the prices are on their way do not ask for them again
        for _ in 0..3 {
            bench.edit(FilterAction::Reload);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        assert_eq!(bench.prices.calls(), 1);
        bench.show(false);
        tokio::time::sleep(Duration::from_secs(1)).await;
        bench.prices.open.send_replace(true);
        tokio::time::sleep(DAY).await;
        assert_eq!(bench.prices.served.load(Ordering::Relaxed), 0);

        bench.show(true);
        bench.audit().await;
        assert_eq!(bench.prices.calls(), 2);
    });
}

#[test]
fn an_edit_after_a_failure_does_not_ask_again() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        let kind = "divination";
        bench.apply(&audit, kind, &["The Patient"]).await;
        bench.prices.set(None);
        bench.until(|audit| audit.status == Status::Failed).await;
        let calls = bench.prices.calls();
        let state = bench.undo().await;
        assert_eq!(state.notice, Some(sift_core::audit::Notice::Restored(1)));
        assert_eq!((state.undo, state.status), (None, Status::Failed));
        tokio::time::sleep(DAY).await;
        assert_eq!(bench.prices.calls(), calls);
        bench.prices.set(Some(book(Game::Poe1)));
        bench.send(Request::Retry(Game::Poe1)).await;
        assert_eq!(moves(category(&*bench.audit().await, kind)).len(), 2);
    });
}
