//! The audit follows the league and the currency of the settings

use sift_core::{audit::Notice, settings::Currency};

use super::*;

fn league(name: &str) -> LeagueId {
    LeagueId(name.to_owned())
}

#[test]
fn another_league_brings_its_own_prices() {
    run(async {
        for game in GAMES {
            let (mut bench, before) = Bench::ready(game).await;
            assert_eq!(
                *bench.prices.league.lock().unwrap(),
                Some(league("Standard"))
            );
            bench.prices.open.send_replace(false);
            bench.choose(|chosen| chosen.league = league("Keepers"));
            // Prices of the other league are gone at once
            bench.until(|audit| audit.status == Status::Loading).await;
            assert_eq!(bench.prices.calls(), 2);
            let dearer = |line: &mut PriceLine| line.value *= 2.0;
            bench.prices.set(Some(adjusted(&book(game), dearer)));
            bench.prices.open.send_replace(true);
            let after = bench.audit().await;
            assert_eq!(
                *bench.prices.league.lock().unwrap(),
                Some(league("Keepers"))
            );
            assert_ne!(after.categories, before.categories);
        }
    });
}

#[test]
fn moves_for_the_former_league_are_refused() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        let request = Request::Apply {
            game: bench.game,
            audit: Arc::clone(&audit),
            kind: "divination".to_owned(),
            bases: vec!["The Patient".to_owned()],
        };
        // The moves wait for the prices when the league changes
        bench.prices.open.send_replace(false);
        bench.send(request).await;
        bench.until(|audit| audit.busy).await;
        bench.choose(|chosen| chosen.league = league("Keepers"));
        tokio::time::sleep(Duration::from_secs(1)).await;
        bench.prices.open.send_replace(true);
        assert_eq!(bench.answer().await.notice, Some(Notice::Outdated));

        // The view may still hold the old list
        let state = bench.apply(&audit, "divination", &["The Patient"]).await;
        assert_eq!(state.notice, Some(Notice::Outdated));
        assert_eq!(state.undo, None);
    });
}

#[test]
fn a_league_change_wins_over_prices_that_arrive_with_it() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        bench.prices.open.send_replace(false);
        bench
            .send(Request::Apply {
                game: bench.game,
                audit,
                kind: "divination".to_owned(),
                bases: vec!["The Patient".to_owned()],
            })
            .await;
        bench.until(|audit| audit.busy).await;
        // The audit reads its clock next once it has the prices
        let (preferences, game) = (bench.preferences.clone(), bench.game);
        let change = move || {
            preferences.send_modify(|preferences| {
                let mut chosen = preferences.game(game).as_ref().clone();
                chosen.league = league("Keepers");
                preferences.set_game(game, chosen);
            });
        };
        *bench.interruption.lock().unwrap() = Some(Box::new(change));
        bench.prices.open.send_replace(true);
        let state = bench.answer().await;
        assert!(bench.interruption.lock().unwrap().is_none());
        assert_eq!(state.notice, Some(Notice::Outdated));
        assert_eq!(state.undo, None);
    });
}

#[test]
fn unsaved_moves_outlive_the_choice_of_another_filter() {
    run(async {
        let (mut bench, before) = Bench::ready(Game::Poe1).await;
        let other = bench.dir.path().join("Other.filter");
        fs::write(&other, filter(Game::Poe1)).unwrap();
        bench.apply(&before, "divination", &["The Patient"]).await;
        bench.choose(|chosen| {
            chosen.filter = Some(other);
            chosen.league = league("Keepers");
        });
        bench.until(|audit| audit.status == Status::Loading).await;
        let edited = bench.audit().await;
        let cards = |audit: &Audit| moves(category(audit, "divination"));
        assert_ne!(cards(&edited), cards(&before));
        assert!(bench.now().undo.is_some(), "the moves are still there");

        bench.saved().await;
        bench.until(|audit| audit.undo.is_none()).await;
        assert_eq!(cards(&*bench.audit().await), cards(&before));
    });
}

#[test]
fn another_currency_asks_and_compares_nothing() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        assert!(audit.divine.is_some());
        assert_eq!(bench.now().currency, Currency::Divine);
        bench.choose(|chosen| chosen.currency = Currency::Base);
        let state = bench.until(|audit| audit.currency == Currency::Base).await;
        assert!(Arc::ptr_eq(&list(&state).unwrap(), &audit));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!bench.now().busy);
        assert_eq!(bench.prices.calls(), 1);
    });
}

#[test]
fn a_league_that_ended_has_no_prices_to_ask_for() {
    run(async {
        let (mut bench, _) = Bench::ready(Game::Poe2).await;
        bench.choose(|chosen| chosen.league_ended = true);
        let ended = bench
            .until(|audit| audit.status == Status::LeagueEnded)
            .await;
        assert!(!ended.busy);
        bench.edit(FilterAction::Reload);
        bench.send(Request::Retry(bench.game)).await;
        tokio::time::sleep(Duration::from_hours(24)).await;
        assert_eq!(bench.prices.calls(), 1);
        bench.choose(|chosen| {
            chosen.league = league("Keepers");
            chosen.league_ended = false;
        });
        bench.audit().await;
        assert_eq!(bench.prices.calls(), 2);
    });
}

#[test]
fn another_league_is_tried_after_a_failure_but_only_on_screen() {
    run(async {
        let mut bench = Bench::start(Game::Poe1, &filter(Game::Poe1), None);
        bench.show(true);
        bench.until(|audit| audit.status == Status::Failed).await;
        bench.prices.set(Some(book(Game::Poe1)));
        bench.choose(|chosen| chosen.league = league("Keepers"));
        bench.audit().await;
        assert_eq!(bench.prices.calls(), 2);

        bench.show(false);
        tokio::time::sleep(Duration::from_secs(1)).await;
        bench.choose(|chosen| chosen.league = league("Hardcore"));
        bench.until(|audit| audit.status == Status::Loading).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(bench.prices.calls(), 2);
        bench.show(true);
        bench.audit().await;
        assert_eq!(
            *bench.prices.league.lock().unwrap(),
            Some(league("Hardcore"))
        );
    });
}
