//! What the history keeps of each check

use sift_core::{
    Command,
    history::{Checks, HistoryState, LIMIT, PastCheck, Problem},
    price_check::{Prices, Request, ShownPrice},
    settings::{GamePreferences, Preferences},
};
use sift_game::{Game, LeagueId};
use sift_store::CheckRecord;

use crate::{Bench, Reply, block_on, entries, ring, row, starforge};

/// Names and prices of the first list that `fits`
async fn wait(bench: &mut Bench, expected: &[(&str, Option<&str>)]) -> Vec<PastCheck> {
    let list = bench
        .until(|state| {
            let rows = entries(state, Game::Poe1).iter().map(row);
            rows.eq(expected.iter().map(|(name, price)| {
                let price = price.map(str::to_owned);
                ((*name).to_owned(), price)
            }))
        })
        .await;
    entries(&list, Game::Poe1).to_vec()
}

#[test]
fn a_check_is_recorded_once_with_the_price_that_arrives_later() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.reply(Reply::Held(5.0));
        let check = bench.start_check(&ring("Rapture Loop"));
        let [waiting] = wait(&mut bench, &[("Rapture Loop", None)])
            .await
            .try_into()
            .unwrap();
        assert_eq!(waiting.base.as_deref(), Some("Two-Stone Ring"));
        bench.release();
        check.await.unwrap().unwrap();
        let priced = wait(&mut bench, &[("Rapture Loop", Some("5 chaos"))]).await;
        assert_eq!(priced[0].id, waiting.id, "the same row");
        let current = bench.history().current;
        assert_eq!(current, Some((bench.active().id, waiting.id)));
    });
}

#[test]
fn a_search_that_fails_or_finds_nothing_leaves_no_price() {
    block_on(async {
        let mut bench = Bench::start().await;
        for (name, reply) in [
            ("Empty Loop", Reply::Nothing),
            ("Failed Loop", Reply::Broken),
        ] {
            bench.reply(reply);
            bench.check(&ring(name)).await;
        }
        wait(&mut bench, &[("Failed Loop", None), ("Empty Loop", None)]).await;
    });
}

#[test]
fn a_price_that_first_shows_on_a_later_page_is_recorded() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.reply(Reply::Paged(5.0));
        bench.check(&ring("Rapture Loop")).await;
        wait(&mut bench, &[("Rapture Loop", None)]).await;
        let more = Request::More(bench.active().search);
        bench.send(Command::Prices(more)).await;
        wait(&mut bench, &[("Rapture Loop", Some("5 chaos"))]).await;
    });
}

#[test]
fn a_price_that_arrives_after_the_next_check_is_not_recorded() {
    block_on(async {
        let mut bench = Bench::start().await;
        // The first answer tells the limiter that two searches may run at once
        bench.check(&ring("First Loop")).await;
        bench.reply(Reply::Held(5.0));
        let older = bench.start_check(&ring("Older Loop"));
        let first = ("First Loop", Some("5 chaos"));
        wait(&mut bench, &[("Older Loop", None), first]).await;
        bench.reply(Reply::Listed(7.0));
        bench.check(&ring("Newer Loop")).await;
        bench.release();
        older.await.unwrap().unwrap();
        let rows = [("Newer Loop", Some("7 chaos")), ("Older Loop", None), first];
        wait(&mut bench, &rows).await;
    });
}

#[test]
fn an_estimate_leads_and_a_new_search_only_replaces_a_listing() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.reply(Reply::Listed(5.0));
        bench.check(&starforge()).await;
        let estimated = [("Starforge", Some("~705 Chaos Orb"))];
        wait(&mut bench, &estimated).await;
        bench.reply(Reply::Listed(9.0));
        bench.search_again().await;
        wait(&mut bench, &estimated).await;

        bench.reply(Reply::Listed(5.0));
        bench.check(&ring("Rapture Loop")).await;
        bench.reply(Reply::Listed(9.0));
        bench.search_again().await;
        let rows = [("Rapture Loop", Some("9 chaos")), estimated[0]];
        wait(&mut bench, &rows).await;
        bench.reply(Reply::Nothing);
        bench.search_again().await;
        bench.settle().await;
        wait(&mut bench, &rows).await;
    });
}

#[test]
fn a_price_of_another_league_gets_a_row_of_its_own() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.check(&ring("Rapture Loop")).await;
        wait(&mut bench, &[("Rapture Loop", Some("5 chaos"))]).await;
        let mut preferences = Preferences::default();
        let chosen = GamePreferences {
            league: LeagueId("Keepers".to_owned()),
            ..GamePreferences::default()
        };
        preferences.set_game(Game::Poe1, chosen);
        bench.preferences.send_replace(preferences);
        bench.reply(Reply::Listed(9.0));
        bench.search_again().await;
        let rows = [
            ("Rapture Loop", Some("9 chaos")),
            ("Rapture Loop", Some("5 chaos")),
        ];
        let listed = wait(&mut bench, &rows).await;
        assert_eq!(bench.history().current.unwrap().1, listed[0].id);
        bench.reply(Reply::Listed(7.0));
        bench.search_again().await;
        let rows = [("Rapture Loop", Some("7 chaos")), rows[1]];
        assert_eq!(wait(&mut bench, &rows).await[0].id, listed[0].id);
    });
}

#[test]
fn checking_an_item_again_moves_it_up_once_it_has_a_price() {
    block_on(async {
        let mut bench = Bench::start().await;
        for (name, amount) in [("First Loop", 5.0), ("Second Loop", 6.0)] {
            bench.reply(Reply::Listed(amount));
            bench.check(&ring(name)).await;
        }
        bench.advance(60);
        bench.reply(Reply::Broken);
        bench.check(&ring("First Loop")).await;
        let both = [
            ("First Loop", None),
            ("Second Loop", Some("6 chaos")),
            ("First Loop", Some("5 chaos")),
        ];
        let old = wait(&mut bench, &both).await;
        bench.reply(Reply::Listed(8.0));
        bench.search_again().await;
        let once = [
            ("First Loop", Some("8 chaos")),
            ("Second Loop", Some("6 chaos")),
        ];
        let new = wait(&mut bench, &once).await;
        assert_eq!(new[0].id, old[0].id);
    });
}

#[test]
fn checks_that_follow_each_other_at_once_are_all_recorded() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.reply(Reply::Listed(5.0));
        for index in 0..10 {
            // Nothing between them lets the service run
            let text = ring(&format!("Loop {index}"));
            bench.check(&text).await;
        }
        let ten = |state: &_| {
            let checks = entries(state, Game::Poe1);
            checks.len() == 10 && checks.iter().all(|check| check.price.is_some())
        };
        bench.until(ten).await;
    });
}

#[test]
fn the_history_survives_a_restart_and_keeps_the_newest_of_each_game() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench.reply(Reply::Listed(5.0));
        bench.check(&ring("Oldest Loop")).await;
        wait(&mut bench, &[("Oldest Loop", Some("5 chaos"))]).await;
        let mut bench = bench.restart().await;
        wait(&mut bench, &[("Oldest Loop", Some("5 chaos"))]).await;

        for index in 1..LIMIT {
            let record = CheckRecord {
                game: "poe1".to_owned(),
                league: "Standard".to_owned(),
                at: 1,
                name: format!("Loop {index}"),
                base: None,
                price: None,
                item: ring(&format!("Loop {index}")),
            };
            bench.store.history().add(&record, LIMIT).await.unwrap();
        }
        bench.check(&ring("Newest Loop")).await;
        let limit = usize::try_from(LIMIT).unwrap();
        let newest = |state: &_| {
            let newest = entries(state, Game::Poe1).first();
            newest.is_some_and(|check| check.name == "Newest Loop")
        };
        let state = bench.until(newest).await;
        let checks = entries(&state, Game::Poe1);
        assert_eq!(checks.len(), limit);
        assert!(checks.iter().all(|check| check.name != "Oldest Loop"));
    });
}

#[test]
fn a_store_that_fails_never_stops_a_price_check() {
    block_on(async {
        let mut bench = Bench::start().await;
        bench
            .until(|state| state.checks(Game::Poe1) != &Checks::Loading)
            .await;
        bench.store.clone().close().await.unwrap();
        bench.reply(Reply::Listed(5.0));
        bench.check(&ring("Rapture Loop")).await;
        assert_ne!(bench.active().prices, Prices::Loading);
        let state = bench.until(|state| state.problem.is_some()).await;
        assert_eq!(state.problem, Some(Problem::NotSaved));
        assert_eq!(entries(&state, Game::Poe1), [], "the list stays");
    });
}

#[test]
fn a_store_that_was_never_readable_says_so() {
    block_on(async {
        let mut bench = Bench::start_with(|store| async move {
            store.close().await.unwrap();
        })
        .await;
        let failed = |state: &HistoryState| {
            [Game::Poe1, Game::Poe2].map(|game| state.checks(game) == &Checks::Failed) == [true; 2]
        };
        bench.until(failed).await;
    });
}

#[test]
fn item_text_stays_out_of_debug_output() {
    block_on(async {
        let mut bench = Bench::start().await;
        let noted = format!("{}--------\nNote: secret words\n", ring("Rapture Loop"));
        bench.check(&noted).await;
        let text = bench.active().card.text.clone();
        assert_eq!(text.as_str(), noted);
        for shown in [format!("{text:?}"), format!("{:?}", bench.active())] {
            assert!(!shown.contains("secret"), "{shown}");
        }
        let price = ShownPrice {
            amount: 5.0,
            currency: "chaos".to_owned(),
            estimated: false,
        };
        let shown = |state: &_| {
            let checks = entries(state, Game::Poe1);
            checks
                .first()
                .is_some_and(|check| check.price.as_ref() == Some(&price))
        };
        let state = bench.until(shown).await;
        assert!(!format!("{state:?}").contains("secret"));
    });
}
