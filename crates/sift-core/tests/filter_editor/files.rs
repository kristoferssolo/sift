//! Loading, saving, conflicts and backups through the running service

use std::{fs, sync::Arc, time::Duration};

use sift_core::{
    filter_editor::{FilterAction, FilterView, Fit, Focus, Notice, Unreadable},
    price_check::{PriceCheckState, SearchId},
};
use sift_filter::{Edit, EditError, FontSize, LastBase, Setting, Visibility};
use tokio::time::timeout;

use crate::{Bench, GAME, armour_text, filter, has_rule, hide, ring_text, rule, run};

#[test]
fn only_save_writes_and_the_verdict_follows_it() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.verdict(Visibility::Show).await;
        let original = bench.on_disk();
        bench.send(hide(block));
        let edited = bench.until(|view| view.modified).await;
        assert_eq!(rule(&edited.focus).visibility, Visibility::Hide);
        assert_eq!(edited.file, "Mapping.filter");
        assert_eq!(bench.on_disk(), original, "nothing is saved yet");
        assert_eq!(edited.backups.len(), 0);
        assert_eq!(
            bench.data.prepare(&armour_text(GAME)).unwrap().verdict,
            Some(Visibility::Show),
            "verdicts read the saved filter"
        );

        bench.send(FilterAction::Save);
        let saved = bench.until(|view| !view.modified).await;
        assert_eq!(saved.notice, None);
        assert_eq!(saved.backups.len(), 1);
        assert!(saved.can_undo, "undo reaches past a save");
        let hidden = original.replace(
            "Show # $type->rares->gear $tier->t2",
            "Hide # $type->rares->gear $tier->t2",
        );
        assert_eq!(bench.on_disk(), hidden);
        bench.verdict(Visibility::Hide).await;
        let card = bench.data.prepare(&armour_text(GAME)).unwrap();
        assert_eq!(card.verdict, Some(Visibility::Hide), "and for new checks");
    });
}

#[test]
fn unsaved_edits_outlive_the_next_item() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        bench.until(|view| view.modified).await;
        bench.check(&ring_text());
        let ring = bench
            .until(|view| has_rule(view) && rule(&view.focus).id != block)
            .await;
        assert!(ring.modified && ring.can_undo);
        bench.check(&armour_text(GAME));
        let back = bench
            .until(|view| has_rule(view) && rule(&view.focus).id == block)
            .await;
        assert_eq!(rule(&back.focus).visibility, Visibility::Hide);
    });
}

#[test]
fn a_conflict_never_overwrites_by_itself() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        bench.until(|view| view.modified).await;
        let theirs = format!("# Edited elsewhere\n{}", bench.on_disk());
        fs::write(bench.path(), &theirs).unwrap();

        bench.send(FilterAction::Save);
        let changed = Some(Notice::Changed { saving: true });
        let conflict = bench.until(|view| view.notice == changed).await;
        assert!(conflict.modified, "the edits are all there");
        assert_eq!(bench.on_disk(), theirs);

        // Keep editing: still no silent save
        bench.send(FilterAction::Dismiss);
        bench.until(|view| view.notice.is_none()).await;
        bench.send(FilterAction::Save);
        bench.until(|view| view.notice == changed).await;
        assert_eq!(bench.on_disk(), theirs);

        bench.send(FilterAction::Reload);
        let reloaded = bench.until(|view| view.notice.is_none()).await;
        assert!(!reloaded.modified && !reloaded.can_undo);
        assert_eq!(rule(&reloaded.focus).visibility, Visibility::Show);
        assert_eq!(bench.on_disk(), theirs);
    });
}

#[test]
fn overwriting_a_conflict_keeps_the_other_version_as_a_backup() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        bench.until(|view| view.modified).await;
        let theirs = "Show\n  SetFontSize 20\n";
        fs::write(bench.path(), theirs).unwrap();
        bench.send(FilterAction::Save);
        bench.until(|view| view.notice.is_some()).await;

        bench.send(FilterAction::Overwrite);
        let saved = bench.until(|view| !view.modified).await;
        assert_eq!(saved.notice, None);
        assert!(bench.on_disk().contains("Hide # $type->rares->gear"));
        bench.verdict(Visibility::Hide).await;

        let [backup] = saved.backups.as_slice() else {
            panic!("one backup, not {:?}", saved.backups);
        };
        bench.send(FilterAction::Restore(*backup));
        let restored = bench.until(|view| view.backups.len() == 2).await;
        assert_eq!(bench.on_disk(), theirs);
        let size = rule(&restored.focus).style.font_size;
        assert_eq!(size, FontSize::new(20).ok(), "the editor shows it");
        assert!(!restored.modified && !restored.can_undo);
        bench.verdict(Visibility::Show).await;
    });
}

#[test]
fn a_failed_overwrite_does_not_let_the_next_save_through() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        let theirs = "Show\n";
        fs::write(bench.path(), theirs).unwrap();
        bench.send(FilterAction::Save);
        bench.until(|view| view.notice.is_some()).await;

        let writable = fs::metadata(bench.path()).unwrap().permissions();
        let mut protected = writable.clone();
        protected.set_readonly(true);
        fs::set_permissions(bench.path(), protected).unwrap();
        bench.send(FilterAction::Overwrite);
        let refused = Some(Notice::WriteProtected);
        bench.until(|view| view.notice == refused).await;

        fs::set_permissions(bench.path(), writable).unwrap();
        bench.send(FilterAction::Save);
        let changed = Some(Notice::Changed { saving: true });
        assert!(bench.until(|view| view.notice == changed).await.modified);
        assert_eq!(bench.on_disk(), theirs);
    });
}

#[test]
fn a_backup_does_not_replace_a_file_that_changed_on_disk() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        bench.send(hide(block));
        bench.send(FilterAction::Save);
        let saved = bench.until(|view| !view.backups.is_empty()).await;
        let theirs = "Show\n";
        fs::write(bench.path(), theirs).unwrap();
        bench.send(FilterAction::Restore(saved.backups[0]));
        let conflict = bench.until(|view| view.notice.is_some()).await;
        assert_eq!(conflict.notice, Some(Notice::Changed { saving: false }));
        assert_eq!(bench.on_disk(), theirs);
    });
}

#[test]
fn a_missing_file_keeps_the_edits_and_can_come_back() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        let original = bench.on_disk();
        bench.send(hide(block));
        bench.until(|view| view.modified).await;
        fs::remove_file(bench.path()).unwrap();
        for action in [FilterAction::Save, FilterAction::Overwrite] {
            bench.send(action);
            let gone = Some(Notice::Missing);
            assert!(bench.until(|view| view.notice == gone).await.modified);
            bench.send(FilterAction::Dismiss);
            bench.until(|view| view.notice.is_none()).await;
        }
        bench.send(FilterAction::Reload);
        let failed = Some(Notice::ReloadFailed(Unreadable::Missing));
        assert!(bench.until(|view| view.notice == failed).await.modified);

        fs::write(bench.path(), original).unwrap();
        bench.send(FilterAction::Save);
        bench.until(|view| !view.modified).await;
        assert!(bench.on_disk().contains("Hide # $type->rares->gear"));
    });
}

#[test]
fn an_unreadable_filter_loads_once_it_is_fixed() {
    run(async {
        let mut bench = Bench::start(None);
        let missing = Focus::Unreadable(Unreadable::Missing);
        bench.until(|view| view.focus == missing).await;
        fs::write(bench.path(), b"Show \xff\n").unwrap();
        bench.send(FilterAction::Reload);
        let not_text = Focus::Unreadable(Unreadable::NotText);
        bench.until(|view| view.focus == not_text).await;

        bench.check(&armour_text(GAME));
        fs::write(bench.path(), filter(GAME)).unwrap();
        bench.send(FilterAction::Reload);
        let loaded = bench.until(has_rule).await;
        assert_eq!(rule(&loaded.focus).fit, Fit::Decides);
        bench.verdict(Visibility::Show).await;
    });
}

#[test]
fn a_refused_edit_says_why_until_the_next_request() {
    run(async {
        let (mut bench, _) = Bench::with_armour().await;
        let view = bench.until(has_rule).await;
        let shown = rule(&view.focus);
        let first = shown.tiers.as_ref().unwrap()[0].block;
        let edit = Edit::RemoveBase {
            block: first,
            base: "Sacrificial Garb".to_owned(),
            last: LastBase::Refuse,
        };
        bench.send(FilterAction::Edit {
            edit: edit.clone(),
            drag: None,
        });
        let refused = bench.until(|view| view.notice.is_some()).await;
        let error = EditError::LastBase("Sacrificial Garb".to_owned());
        assert_eq!(refused.notice, Some(Notice::Refused { edit, error }));
        assert!(!refused.modified);
        bench.send(FilterAction::Undo);
        bench.until(|view| view.notice.is_none()).await;
    });
}

#[test]
fn a_loaded_file_tells_its_kind_or_leaves_it_as_it_was() {
    run(async {
        let ruthless = [Visibility::Show, Visibility::Minimal];
        let normal = [Visibility::Show, Visibility::Hide];
        let mut bench = Bench::start(Some("Minimal\n"));
        bench.check(&armour_text(GAME));
        let first = bench.until(has_rule).await;
        assert_eq!(rule(&first.focus).choices, ruthless);
        let block = rule(&first.focus).id;
        let to = Visibility::Show;
        let edit = Edit::Visibility { block, to };
        bench.send(FilterAction::Edit { edit, drag: None });
        bench.send(FilterAction::Save);
        let saved = bench.until(|view| !view.backups.is_empty()).await;
        assert_eq!(bench.on_disk(), "Show\n");
        assert_eq!(rule(&saved.focus).choices, ruthless);

        // Nothing in the file says what it is, so it is what it was
        fs::write(bench.path(), "Show\n\tSetFontSize 20\n").unwrap();
        bench.send(FilterAction::Reload);
        let sized = |size| {
            move |view: &FilterView| {
                has_rule(view) && rule(&view.focus).style.font_size == FontSize::new(size).ok()
            }
        };
        let same = bench.until(sized(20)).await;
        assert_eq!(rule(&same.focus).choices, ruthless);

        // Another filter took its place
        fs::write(bench.path(), "Hide\n\tSetFontSize 21\n").unwrap();
        bench.send(FilterAction::Reload);
        let other = bench.until(sized(21)).await;
        assert_eq!(rule(&other.focus).choices, normal);

        bench.send(FilterAction::Restore(saved.backups[0]));
        let restored = bench.until(|view| view.backups.len() == 2).await;
        assert_eq!(bench.on_disk(), "Minimal\n");
        assert_eq!(rule(&restored.focus).choices, ruthless);
    });
}

#[test]
fn a_flood_of_drag_values_ends_on_the_last_one() {
    run(async {
        let (mut bench, block) = Bench::with_armour().await;
        for size in 18..=45 {
            let setting = Setting::FontSize(FontSize::new(size).unwrap());
            let edit = Edit::Set { block, setting };
            let drag = Some(1);
            bench.send(FilterAction::Edit { edit, drag });
        }
        let largest = FontSize::new(45).ok();
        bench
            .until(|view| rule(&view.focus).style.font_size == largest)
            .await;
        bench.send(FilterAction::Undo);
        let undone = bench.until(|view| !view.can_undo).await;
        assert!(!undone.modified);
    });
}

#[test]
fn an_idle_editor_wakes_for_nothing_and_ends_with_the_core() {
    run(async {
        let (mut bench, _) = Bench::with_armour().await;
        bench.verdict(Visibility::Show).await;
        bench.core.filter.borrow_and_update();
        // New prices of the same item leave the editor alone
        bench.price_check.send_modify(|state| {
            if let PriceCheckState::Active(check) = state {
                Arc::make_mut(check).search = SearchId(9);
            }
        });
        let idle = timeout(Duration::from_millis(200), bench.core.filter.changed()).await;
        assert!(idle.is_err(), "nothing changed, nothing published");
        let Bench { core, running, .. } = bench;
        drop(core);
        let ended = timeout(Duration::from_secs(10), running).await;
        assert!(ended.is_ok_and(|ended| ended.is_ok()));
    });
}
