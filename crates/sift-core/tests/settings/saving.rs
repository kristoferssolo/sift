//! When the file is written and when it is left alone

use std::{fs, path::Path, time::Duration};

use sift_core::settings::{
    Change, FileState, HotkeyAction, Leagues, Position, Request, SaveState, Sellers, Unusable,
};
use sift_game::Game;
use sift_store::Settings;
use tokio::time::timeout;

use crate::{Bench, GAME, block_on};

#[test]
fn a_change_shows_at_once_and_is_saved_only_after_the_write() {
    block_on(async {
        let mut bench = Bench::start(None).await;
        assert!(!bench.path().exists(), "starting writes nothing");
        bench.change(Change::NewProfile("Mapping".to_owned()));
        let shown = bench.until(|state| !state.game(GAME).profiles.is_empty());
        let shown = shown.await;
        assert_ne!(shown.save, SaveState::Unchanged);
        bench.until(|state| state.save == SaveState::Saved).await;
        let saved = bench.saved();
        assert_eq!(saved.game(GAME).active().unwrap().name(), "Mapping");
    });
}

#[test]
fn the_last_of_many_quick_changes_lands() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        for round in 0..200 {
            bench.change(Change::Move(Position { x: round, y: 0 }));
            if round % 20 == 0 {
                tokio::task::yield_now().await;
            }
        }
        let last = Some(Position { x: 199, y: 0 });
        bench
            .until(|state| {
                state.game(GAME).chosen.position == last && state.save == SaveState::Saved
            })
            .await;
        assert_eq!(bench.saved().game(GAME).position, last);
    });
}

#[test]
fn quitting_right_after_a_change_still_writes_it() {
    block_on(async {
        let bench = Bench::with_profile().await;
        bench.change(Change::Sellers(Sellers::All));
        let dir = bench.quit().await;
        let bench = Bench::in_dir(dir).await;
        let chosen = bench.core.settings.borrow().game(GAME).chosen.clone();
        assert_eq!(chosen.sellers, Sellers::All);
        assert_eq!(bench.core.settings.borrow().save, SaveState::Unchanged);
    });
}

#[test]
fn a_failed_write_keeps_the_choice_and_can_be_tried_again() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let before = bench.on_disk();
        bench.block();
        bench.change(Change::Sellers(Sellers::All));
        let failed = bench.until(|state| state.save == SaveState::Failed).await;
        assert_eq!(failed.game(GAME).chosen.sellers, Sellers::All);
        assert_eq!(bench.on_disk(), before);

        // Opening the tab again or another change tries once more
        bench.unblock();
        bench.send(Request::Refresh(GAME));
        bench.until(|state| state.save == SaveState::Saved).await;
        let saved = bench.saved();
        assert_eq!(saved.game(GAME).active().unwrap().sellers, Sellers::All);
    });
}

/// Settings that cannot be used: changes are ignored and the file stays
async fn check_untouched(bench: &mut Bench, text: &str, why: Unusable) {
    let state = bench.until(|state| state.file != FileState::Loading).await;
    assert_eq!(state.file, FileState::Unusable(why));
    bench.change(Change::NewProfile("Mapping".to_owned()));
    bench.send(Request::Refresh(GAME));
    bench.send(Request::Reload);
    // Taken after the requests above, so they are done when it shows
    bench.send(Request::HotkeysTaken {
        game: GAME,
        actions: vec![HotkeyAction::Regex],
    });
    let state = bench
        .until(|state| !state.game(GAME).taken.is_empty())
        .await;
    assert_eq!(state.save, SaveState::Unchanged);
    assert_eq!(state.game(GAME).profiles, Vec::<String>::new());
    assert_eq!(bench.on_disk(), text);
}

#[test]
fn the_file_of_a_newer_sift_is_never_written() {
    block_on(async {
        let text = "schema = 99\nnew = true\n";
        let mut bench = Bench::start(Some(text)).await;
        check_untouched(&mut bench, text, Unusable::Newer).await;
        bench.send(Request::StartOver);
        let dir = bench.quit().await;
        let path = dir.path().join("config/settings.toml");
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    });
}

#[test]
fn a_damaged_file_stays_until_the_user_starts_over() {
    block_on(async {
        let text = "schema = [";
        let mut bench = Bench::start(Some(text)).await;
        check_untouched(&mut bench, text, Unusable::Damaged).await;

        bench.send(Request::StartOver);
        bench.until(|state| state.file == FileState::Ready).await;
        bench.change(Change::NewProfile("Mapping".to_owned()));
        bench.until(|state| state.save == SaveState::Saved).await;
        let aside = bench.dir.path().join("config/settings.damaged-1.toml");
        assert_eq!(fs::read_to_string(aside).unwrap(), text, "still there");
        assert_eq!(bench.saved().game(GAME).profiles().len(), 1);
    });
}

#[test]
fn a_file_that_is_no_text_can_be_started_over() {
    block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        fs::create_dir(&config).unwrap();
        fs::write(config.join("settings.toml"), b"\xff\xfes\0c\0").unwrap();
        let mut bench = Bench::in_dir(dir).await;
        let file = bench.core.settings.borrow().file;
        assert_eq!(file, FileState::Unusable(Unusable::Damaged));
        bench.send(Request::StartOver);
        bench.until(|state| state.file == FileState::Ready).await;
    });
}

#[test]
fn a_repaired_file_is_read_again() {
    block_on(async {
        let mut bench = Bench::start(Some("schema = [")).await;
        fs::write(bench.path(), valid(&bench.dir.path().join("other"))).unwrap();
        bench.send(Request::Reload);
        let state = bench.until(|state| state.file == FileState::Ready).await;
        assert_eq!(state.game(GAME).active.as_deref(), Some("Mapping"));
    });
}

/// The text of a settings file with one profile, made in `folder`
fn valid(folder: &Path) -> String {
    let mut settings = Settings::default();
    settings.game_mut(GAME).create("Mapping").unwrap();
    settings.save(folder).unwrap();
    fs::read_to_string(folder.join("settings.toml")).unwrap()
}

#[test]
fn a_file_that_became_unusable_behind_our_back_is_not_replaced() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        let newer = "schema = 99\n";
        fs::write(bench.path(), newer).unwrap();
        bench.change(Change::Sellers(Sellers::All));
        bench.until(|state| state.save == SaveState::Failed).await;
        assert_eq!(bench.on_disk(), newer);
    });
}

#[test]
fn an_idle_service_publishes_and_writes_nothing() {
    block_on(async {
        let mut bench = Bench::with_profile().await;
        // The lists of both games arrive on their own, in either order
        bench
            .until(|state| {
                [Game::Poe1, Game::Poe2]
                    .iter()
                    .all(|game| matches!(state.game(*game).leagues, Leagues::Listed(_)))
            })
            .await;
        let written = fs::metadata(bench.path()).unwrap().modified().unwrap();
        // A change to what is chosen already is none
        bench.change(Change::Sellers(Sellers::Online));
        bench.core.settings.borrow_and_update();
        let idle = timeout(Duration::from_millis(200), bench.core.settings.changed());
        assert!(idle.await.is_err(), "nothing changed, nothing published");
        let now = fs::metadata(bench.path()).unwrap().modified().unwrap();
        assert_eq!(now, written);
    });
}
