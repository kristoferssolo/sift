//! Past checks opened again

use sift_core::{
    history::{EntryId, PastCheck, Problem, Request},
    price_check::{CheckId, PriceCheck, Prices},
};
use sift_game::Game;
use sift_store::CheckRecord;

use crate::{Bench, NOW, Reply, block_on, entries, ring, row, starforge};

/// Two checked items, the older one priced at 5 chaos an hour ago
async fn two_checks() -> (Bench, EntryId) {
    let mut bench = Bench::start().await;
    bench.reply(Reply::Listed(5.0));
    bench.check(&ring("Older Loop")).await;
    bench.advance(3600);
    bench.reply(Reply::Listed(6.0));
    bench.check(&ring("Newer Loop")).await;
    let priced = |check: &PastCheck| check.price.is_some();
    let state = bench
        .until(|state| {
            let checks = entries(state, Game::Poe1);
            checks.len() == 2 && checks.iter().all(priced)
        })
        .await;
    let older = entries(&state, Game::Poe1)[1].id;
    (bench, older)
}

/// Open `entry` as a user who sees the newest check does
async fn open(bench: &Bench, entry: EntryId) {
    let over = Some(bench.active().id);
    bench.ask(Request::Open { entry, over }).await;
}

fn is_reopened(check: &PriceCheck) -> bool {
    check.reopened.is_some()
}

#[test]
fn reopening_shows_the_old_price_and_asks_the_trade_site_nothing() {
    block_on(async {
        let (mut bench, older) = two_checks().await;
        let before = bench.active();
        let requests = bench.requests();
        open(&bench, older).await;
        let check = bench.until_check(is_reopened).await;
        assert!(check.id > before.id);
        assert_eq!(check.card.item.name(), "Older Loop");
        assert_eq!(check.league.0, "Standard");
        assert_eq!(
            (&check.prices, &check.estimate),
            (&Prices::Unsearched, &None)
        );
        let earlier = check.reopened.clone().unwrap();
        assert_eq!(earlier.at, NOW);
        assert_eq!(earlier.price.unwrap().currency, "chaos");

        let current = Some((check.id, older));
        let state = bench.until(|state| state.current == current).await;
        bench.settle().await;
        assert_eq!(bench.requests(), requests);
        assert_eq!(bench.active(), check, "nothing arrives later either");
        let names = ["Newer Loop", "Older Loop"];
        let listed = entries(&state, Game::Poe1).iter().map(|it| &it.name);
        assert!(listed.eq(names), "opening records nothing");
    });
}

#[test]
fn a_search_from_a_reopened_item_replaces_its_row() {
    block_on(async {
        let (mut bench, older) = two_checks().await;
        open(&bench, older).await;
        bench.until_check(is_reopened).await;
        bench.reply(Reply::Nothing);
        bench.search_again().await;
        bench.settle().await;
        let state = bench.history();
        let rows: Vec<_> = entries(&state, Game::Poe1).iter().map(row).collect();
        let old = [("Newer Loop", "6 chaos"), ("Older Loop", "5 chaos")];
        let owned = |rows: [(&str, &str); 2]| {
            rows.map(|(name, price)| (name.to_owned(), Some(price.to_owned())))
        };
        assert_eq!(rows, owned(old), "nothing found, nothing lost");

        bench.reply(Reply::Listed(9.0));
        bench.search_again().await;
        let new = owned([("Older Loop", "9 chaos"), ("Newer Loop", "6 chaos")]);
        let state = bench
            .until(|state| entries(state, Game::Poe1).iter().map(row).eq(new.clone()))
            .await;
        let first = &entries(&state, Game::Poe1)[0];
        assert_eq!(first.at, NOW + 3600);
        assert_eq!(state.current, Some((bench.active().id, first.id)));
        let earlier = bench.active().reopened.clone().unwrap();
        assert_eq!(earlier.at, NOW, "the card keeps showing what it was");
    });
}

#[test]
fn a_search_from_a_reopened_item_also_looks_up_its_estimate() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.check(&starforge()).await;
        let first = |state: &_| entries(state, Game::Poe1).first().cloned();
        let priced = |state: &_| first(state).is_some_and(|it| it.price.is_some());
        let entry = first(&bench.until(priced).await).unwrap().id;
        open(&bench, entry).await;
        let check = bench.until_check(is_reopened).await;
        assert_eq!(check.estimate, None);
        bench.search_again().await;
        bench.until_check(|check| check.estimate.is_some()).await;
    });
}

#[test]
fn an_item_copied_meanwhile_stays_and_the_last_click_wins() {
    block_on(async {
        let (mut bench, older) = two_checks().await;
        let newer = entries(&bench.history(), Game::Poe1)[0].id;
        let seen = Some(CheckId(0));
        bench
            .ask(Request::Open {
                entry: older,
                over: seen,
            })
            .await;
        bench.settle().await;
        assert!(!is_reopened(&bench.active()), "a newer item was copied");

        let over = Some(bench.active().id);
        for entry in [older, newer] {
            bench.ask(Request::Open { entry, over }).await;
        }
        bench.settle().await;
        let check = bench.until_check(is_reopened).await;
        assert_eq!(check.card.item.name(), "Newer Loop");
    });
}

#[test]
fn an_item_that_no_longer_parses_is_marked_and_the_rest_still_works() {
    block_on(async {
        let (mut bench, older) = two_checks().await;
        let before = bench.active();
        let broken = CheckRecord {
            game: "poe1".to_owned(),
            league: "Standard".to_owned(),
            at: 0,
            name: "Broken".to_owned(),
            base: None,
            price: None,
            item: "no item".to_owned(),
        };
        let broken = bench.store.history().add(&broken, 9).await.unwrap();
        for entry in [EntryId(broken), EntryId(999)] {
            open(&bench, entry).await;
            let failed = Some(Problem::NotOpened);
            bench.until(|state| state.problem == failed).await;
            bench.settle().await;
            assert_eq!(bench.active(), before);
            bench.ask(Request::Refresh).await;
            bench.until(|state| state.problem.is_none()).await;
        }
        let state = bench.history();
        let marked = entries(&state, Game::Poe1).iter().map(|it| it.unreadable);
        assert!(marked.eq([false, false, true]));
        open(&bench, older).await;
        bench.until_check(is_reopened).await;
    });
}
