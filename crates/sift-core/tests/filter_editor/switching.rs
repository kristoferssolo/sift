//! Opening the filter the settings name

use std::{fs, path::PathBuf};

use sift_core::filter_editor::{FilterAction, FilterView, Focus, Notice, Unreadable, Wanted};
use sift_filter::{Edit, Visibility};

use crate::{Bench, GAME, armour_text, filter, has_rule, hide, opening, rule, run};

/// Whether another filter waits for the edits of this one
fn waits(view: &FilterView) -> bool {
    view.wanted == Wanted::Other
}

/// Another filter next to the open one, which hides everything
fn other(bench: &Bench) -> PathBuf {
    let path = bench.dir.path().join("Leveling.filter");
    fs::write(&path, "Hide\n").unwrap();
    path
}

#[test]
fn another_filter_opens_at_once_and_decides_about_the_shown_item() {
    run(async {
        let (mut bench, _) = Bench::with_armour().await;
        bench.verdict(Visibility::Show).await;
        bench.preferences.send_replace(opening(Some(other(&bench))));
        let opened = bench.until(|view| view.file == "Leveling.filter").await;
        assert!(!waits(&opened) && has_rule(&opened));
        bench.verdict(Visibility::Hide).await;

        let missing = bench.dir.path().join("Gone.filter");
        bench.preferences.send_replace(opening(Some(missing)));
        let gone = bench.until(|view| view.file == "Gone.filter").await;
        assert_eq!(gone.focus, Focus::Unreadable(Unreadable::Missing));

        bench.preferences.send_replace(opening(None));
        let none = bench
            .core
            .filter
            .wait_for(|state| state.get(GAME).is_none());
        assert!(none.await.is_ok(), "no filter is set");
    });
}

#[test]
fn unsaved_edits_hold_the_next_filter_back_until_they_are_saved() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        bench.until(|view| view.modified).await;
        bench.preferences.send_replace(opening(Some(other(&bench))));
        let waiting = bench.until(waits).await;
        assert!(waiting.modified, "the edits are all there");
        assert_eq!(waiting.file, "Mapping.filter");
        assert_eq!(rule(&waiting.focus).visibility, Visibility::Hide);

        // A save that fails keeps them, too
        let theirs = format!("# Edited elsewhere\n{}", bench.on_disk());
        fs::write(bench.path(), &theirs).unwrap();
        bench.send(FilterAction::Save);
        let changed = Some(Notice::Changed { saving: true });
        let failed = bench.until(|view| view.notice == changed).await;
        assert!(failed.modified && waits(&failed));
        assert_eq!(bench.on_disk(), theirs);

        bench.send(FilterAction::Overwrite);
        let opened = bench.until(|view| view.file == "Leveling.filter").await;
        assert!(!waits(&opened) && !opened.modified);
        assert_eq!(opened.notice, None);
        assert!(bench.on_disk().contains("Hide # $type->rares->gear"));
    });
}

#[test]
fn a_late_edit_of_one_filter_never_changes_the_next() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        bench.until(|view| view.modified).await;
        let next = other(&bench);
        // As the first rule of the next filter would be, in the same place
        fs::write(&next, filter(GAME)).unwrap();
        bench.preferences.send_replace(opening(Some(next.clone())));
        bench.until(waits).await;
        bench.send(FilterAction::Save);
        bench.send(hide(block));
        let opened = bench
            .until(|view| view.file == "Leveling.filter" && view.notice.is_some())
            .await;
        assert!(!opened.modified);
        let refused = matches!(opened.notice, Some(Notice::Refused { .. }));
        assert!(refused, "{:?}", opened.notice);
        bench.send(FilterAction::Save);
        bench.until(|view| view.notice.is_none()).await;
        assert_eq!(fs::read_to_string(next).unwrap(), filter(GAME));
    });
}

#[test]
fn undoing_the_edits_or_choosing_the_open_filter_again_ends_the_wait() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        let next = opening(Some(other(&bench)));
        bench.until(|view| view.modified).await;
        bench.preferences.send_replace(next.clone());
        bench.until(waits).await;
        bench.preferences.send_replace(opening(Some(bench.path())));
        let kept = bench.until(|view| !waits(view)).await;
        assert!(kept.modified);
        assert_eq!(kept.file, "Mapping.filter");

        bench.preferences.send_replace(next);
        bench.until(waits).await;
        bench.send(FilterAction::Undo);
        bench.until(|view| view.file == "Leveling.filter").await;
        assert_eq!(bench.on_disk(), filter(GAME));
    });
}

#[test]
fn the_kind_of_a_filter_outlives_a_restart() {
    run(async {
        let ruthless = [Visibility::Show, Visibility::Minimal];
        let mut bench = Bench::start(Some("Minimal\n"));
        bench.check(&armour_text(GAME));
        let block = rule(&bench.until(has_rule).await.focus).id;
        let to = Visibility::Show;
        let edit = Edit::Visibility { block, to };
        bench.send(FilterAction::Edit { edit, drag: None });
        bench.send(FilterAction::Save);
        bench.until(|view| !view.backups.is_empty()).await;
        assert_eq!(bench.on_disk(), "Show\n", "no sign of its kind is left");

        let mut bench = bench.restart().await;
        bench.check(&armour_text(GAME));
        let restarted = bench.until(has_rule).await;
        assert_eq!(rule(&restarted.focus).choices, ruthless);

        // Another filter without such a sign is a normal one
        let plain = bench.dir.path().join("Plain.filter");
        fs::write(&plain, "Show\n").unwrap();
        bench.preferences.send_replace(opening(Some(plain)));
        let plain = bench.until(|view| view.file == "Plain.filter").await;
        let normal = [Visibility::Show, Visibility::Hide];
        assert_eq!(rule(&plain.focus).choices, normal);
    });
}
