//! What there is to choose, and what a choice changes

use std::fs;

use sift_core::settings::{
    Change, Filters, HotkeyAction, HotkeyRefused, Leagues, Request, SaveState,
};
use sift_game::{Game, LeagueId};
use sift_platform_api::Chord;
use sift_pricing::LeagueChoice;

use crate::{Bench, GAME, block_on};

fn league(id: &str) -> LeagueId {
    LeagueId(id.to_owned())
}

fn fixed(id: &str) -> LeagueChoice {
    LeagueChoice::Fixed(league(id))
}

fn chord(text: &str) -> Chord {
    text.parse().unwrap()
}

#[test]
fn a_new_player_prices_in_the_current_league() {
    block_on(async {
        let mut bench = Bench::start(None).await;
        let listed =
            |game: &sift_core::settings::GameState| matches!(game.leagues, Leagues::Listed(_));
        let game = bench.until_game(listed).await;
        assert_eq!(game.active, None);
        assert_eq!(game.chosen.league, league("Keepers"));
        let preferences = bench.core.preferences.borrow().clone();
        assert_eq!(preferences.game(GAME).league, league("Keepers"));
        assert!(!bench.path().exists(), "nothing was chosen");
    });
}

#[test]
fn a_league_that_ended_stays_chosen_until_the_user_picks_another() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        bench.change(Change::League(fixed("Keepers")));
        bench
            .until_game(|game| game.chosen.league == league("Keepers"))
            .await;
        bench.lists.set(Some(&["Dawn", "Standard"]));
        bench.send(Request::Refresh(GAME));
        let game = bench.until_game(|game| game.chosen.league_ended).await;
        assert_eq!(game.chosen.league, league("Keepers"));

        let dir = bench.quit().await;
        let mut bench = Bench::in_dir(dir).await;
        let game = bench.until_game(|game| !game.chosen.league_ended).await;
        assert_eq!(game.chosen.league, league("Keepers"), "it was saved");

        bench.change(Change::League(fixed("Standard")));
        let game = bench
            .until_game(|game| game.chosen.league == league("Standard"))
            .await;
        assert!(!game.chosen.league_ended);
        let selected = bench.lists.selected.lock().unwrap().clone();
        assert_eq!(
            selected.last(),
            Some(&(GAME, fixed("Standard"))),
            "prices follow"
        );
    });
}

#[test]
fn the_current_league_moves_on_and_a_named_one_does_not() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let game = bench.until_game(|game| game.current_league.is_some()).await;
        assert_eq!(game.league, LeagueChoice::default());
        assert_eq!(game.chosen.league, league("Keepers"));

        // A new league starts while the current one is chosen
        bench.lists.set(Some(&["Dawn", "Standard"]));
        bench.send(Request::Refresh(GAME));
        let game = bench
            .until_game(|game| game.chosen.league == league("Dawn"))
            .await;
        assert_eq!(game.current_league.as_deref(), Some("Dawn"));
        assert_eq!(game.league, LeagueChoice::default());
        assert!(!game.chosen.league_ended);
        let preferences = bench.core.preferences.borrow().clone();
        assert_eq!(preferences.game(GAME).league, league("Dawn"));

        // By name, the same league stays when the next one starts
        bench.change(Change::League(fixed("Dawn")));
        bench.until_game(|game| game.league == fixed("Dawn")).await;
        bench.lists.set(Some(&["Covens", "Standard"]));
        bench.send(Request::Refresh(GAME));
        let game = bench.until_game(|game| game.chosen.league_ended).await;
        assert_eq!(game.chosen.league, league("Dawn"));
        assert_eq!(game.current_league.as_deref(), Some("Covens"));

        bench.change(Change::League(game.current()));
        let game = bench
            .until_game(|game| game.chosen.league == league("Covens"))
            .await;
        assert!(!game.chosen.league_ended);
        bench.until(|state| state.save == SaveState::Saved).await;
        let selected = bench.lists.selected.lock().unwrap().clone();
        assert_eq!(selected.last(), Some(&(GAME, LeagueChoice::default())));

        let mut bench = Bench::in_dir(bench.quit().await).await;
        let game = bench.until_game(|_| true).await;
        assert_eq!(game.league, LeagueChoice::default(), "it was saved");
    });
}

#[test]
fn an_older_league_list_outlives_a_failure() {
    block_on(async {
        let mut bench = Bench::start(None).await;
        bench
            .until_game(|game| matches!(game.leagues, Leagues::Listed(_)))
            .await;
        bench.lists.set(None);
        bench.send(Request::Refresh(GAME));
        bench.send(Request::Refresh(Game::Poe2));
        // Later than the leagues, as only PoE 1 has a folder here
        fs::create_dir(bench.dir.path().join("filters")).unwrap();
        bench.send(Request::Refresh(GAME));
        let game = bench
            .until_game(|game| matches!(game.filters, Filters::Listed(_)))
            .await;
        assert!(matches!(game.leagues, Leagues::Listed(_)));
    });
}

#[test]
fn opening_the_tab_looks_for_filters_again() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let game = bench.core.settings.borrow().game(GAME).clone();
        assert_eq!(game.filters, Filters::Loading, "not before it is asked");
        bench.send(Request::Refresh(GAME));
        bench
            .until_game(|game| game.filters == Filters::NoFolder)
            .await;

        let folder = bench.dir.path().join("filters");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("Mapping.filter");
        fs::write(&path, "Show\n").unwrap();
        bench.send(Request::Refresh(GAME));
        let found = Filters::Listed(vec![path.clone()].into());
        bench.until_game(|game| game.filters == found).await;

        bench.change(Change::Filter(path.clone()));
        bench
            .until_game(|game| game.chosen.filter == Some(path.clone()))
            .await;
        fs::remove_file(&path).unwrap();
        bench.send(Request::Refresh(GAME));
        let none = Filters::Listed(Vec::new().into());
        let game = bench.until_game(|game| game.filters == none).await;
        assert_eq!(game.chosen.filter, Some(path.clone()), "it stays chosen");
        assert!(game.filter_missing);
        fs::write(&path, "Show\n").unwrap();
        bench.send(Request::Refresh(GAME));
        bench.until_game(|game| !game.filter_missing).await;
    });
}

#[test]
fn a_missing_filter_can_be_anywhere_and_is_forgotten_with_the_choice() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let elsewhere = bench.dir.path().join("Elsewhere.filter");
        fs::write(&elsewhere, "Show\n").unwrap();
        bench.change(Change::Filter(elsewhere.clone()));
        bench.send(Request::Refresh(GAME));
        let game = bench
            .until_game(|game| game.filters == Filters::NoFolder)
            .await;
        assert!(!game.filter_missing, "it is only not in the folder");
        fs::remove_file(&elsewhere).unwrap();
        bench.send(Request::Refresh(GAME));
        bench.until_game(|game| game.filter_missing).await;

        let other = bench.dir.path().join("Other.filter");
        for path in [other, elsewhere] {
            bench.change(Change::Filter(path.clone()));
            let game = bench
                .until_game(|game| game.chosen.filter == Some(path.clone()))
                .await;
            assert!(!game.filter_missing, "nobody looked yet");
        }
    });
}

#[test]
fn profiles_keep_their_own_choices_and_the_other_game_has_its_own() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        bench.change(Change::Size(125.into()));
        bench.change(Change::NewProfile("Leveling".to_owned()));
        bench.change(Change::Size(90.into()));
        bench.until_game(|game| game.chosen.size == 90.into()).await;
        bench.change(Change::SelectProfile("Mapping".to_owned()));
        let game = bench
            .until_game(|game| game.active.as_deref() == Some("Mapping"))
            .await;
        assert_eq!(game.chosen.size, 125.into());
        let names: Vec<_> = game.profiles.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["Mapping", "Leveling"]);
        let other = bench.core.settings.borrow().game(Game::Poe2).clone();
        assert_eq!(other.profiles, []);
        assert_eq!(other.chosen.size, 100.into());
    });
}

#[test]
fn a_hotkey_is_refused_while_another_action_has_it() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let before = bench.core.preferences.borrow().game(GAME).hotkeys.clone();
        let taken = before.get(HotkeyAction::PriceCheck);
        let refused = before.check(HotkeyAction::Regex, taken);
        assert_eq!(refused, Err(HotkeyRefused::Taken(HotkeyAction::PriceCheck)));
        // The service holds to the rule, whoever asks
        bench.change(Change::Hotkey(HotkeyAction::Regex, taken));
        let new = chord("Alt + G");
        bench.change(Change::Hotkey(HotkeyAction::History, new));
        let game = bench
            .until_game(|game| game.chosen.hotkeys.get(HotkeyAction::History) == new)
            .await;
        let regex = HotkeyAction::Regex;
        assert_eq!(game.chosen.hotkeys.get(regex), before.get(regex));
        let bindings = bench
            .core
            .preferences
            .borrow()
            .game(GAME)
            .hotkeys
            .bindings();
        assert_eq!(bindings, game.chosen.hotkeys.bindings());
    });
}

#[test]
fn a_hotkey_another_program_has_is_reported_until_it_changes() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let actions = vec![HotkeyAction::Regex, HotkeyAction::History];
        bench.send(Request::HotkeysTaken {
            game: GAME,
            actions: actions.clone(),
        });
        bench.until_game(|game| game.taken == actions).await;
        let new = chord("Alt + G");
        bench.change(Change::Hotkey(HotkeyAction::Regex, new));
        bench
            .until_game(|game| game.taken == [HotkeyAction::History])
            .await;
        bench.until(|state| state.save == SaveState::Saved).await;
    });
}
