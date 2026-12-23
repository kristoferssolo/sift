//! Applying and undoing through the filter editor

use sift_core::audit::Notice;
use sift_filter::{Edit, FontSize, Setting};

use super::*;

const ORBS: &str = "currency->orbs";

/// Every ticked item of `kind`
fn all<'a>(audit: &'a Audit, kind: &str) -> Vec<&'a str> {
    let changes = category(audit, kind).changes.iter();
    changes.map(|change| change.base.as_str()).collect()
}

/// What Undo would take back
fn undone_kind(audit: &GameAudit) -> Option<&str> {
    audit.undo.as_ref().map(|moves| moves.kind.as_str())
}

/// The lines that differ, as `before` and `after`
fn changed<'a>(before: &'a str, after: &'a str) -> Vec<(&'a str, &'a str)> {
    let (before, after) = (before.split_inclusive('\n'), after.split_inclusive('\n'));
    assert_eq!(before.clone().count(), after.clone().count());
    before.zip(after).filter(|(old, new)| old != new).collect()
}

/// The fixture as the editor has it after its first load
fn opened(game: Game) -> sift_filter::Document {
    sift_filter::Document::parse(filter(game), game).with_load(1)
}

/// Any other edit of the filter
fn restyle(document: &sift_filter::Document) -> FilterAction {
    let block = document.blocks().next().unwrap().id();
    let setting = Setting::FontSize(FontSize::new(20).unwrap());
    let edit = Edit::Set { block, setting };
    FilterAction::Edit { edit, drag: None }
}

impl Bench {
    /// Make another edit, as if in the filter tab
    async fn restyle(&mut self) {
        self.edit(restyle(&opened(self.game)));
        self.view(|view| view.modified && view.can_undo).await;
    }
}

#[test]
fn applying_is_one_unsaved_step_that_touches_only_the_lists() {
    run(async {
        for (game, kind, tiers) in [(Game::Poe1, ORBS, 4), (Game::Poe2, "currency", 3)] {
            let (mut bench, audit) = Bench::ready(game).await;
            let before = filter(game);
            let bases = all(&audit, kind);
            let state = bench.apply(&audit, kind, &bases).await;
            assert_eq!(state.notice, Some(Notice::Applied(bases.len())));
            assert_eq!(undone_kind(&state), Some(kind));
            let list = bench.audit().await;
            assert_eq!(all(&list, kind), [""; 0], "nothing is left to change");
            // The other categories stay as they were
            for other in audit.categories.iter().filter(|c| c.kind != kind) {
                assert_eq!(moves(category(&list, &other.kind)), moves(other));
            }
            assert_eq!(bench.on_disk(), before, "only Save writes the file");
            bench.view(|view| view.modified && view.can_undo).await;

            let saved = bench.saved().await;
            let lines = changed(&before, &saved);
            assert_eq!(lines.len(), tiers, "one line a tier: {lines:?}");
            for (old, new) in lines {
                assert!(old.starts_with("\tBaseType == ") && new.starts_with("\tBaseType == "));
                assert_eq!(
                    old.split_once('#').map(|x| x.1),
                    new.split_once('#').map(|x| x.1)
                );
            }

            // One step takes everything back, also after a save
            let state = bench.undo().await;
            assert_eq!(state.notice, Some(Notice::Restored(bases.len())));
            assert_eq!(state.undo, None);
            assert_eq!(
                moves(category(&*bench.audit().await, kind)),
                moves(category(&audit, kind))
            );
            assert_eq!(bench.on_disk(), saved);
            assert_eq!(bench.saved().await, before);
        }
    });
}

#[test]
fn part_of_a_list_moves_and_the_rest_stays_suggested() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        let state = bench
            .apply(&audit, ORBS, &["Vaal Orb", "Orb of Scouring"])
            .await;
        assert_eq!(state.notice, Some(Notice::Applied(2)));
        let rest: Vec<_> = moves(category(&audit, ORBS))
            .into_iter()
            .filter(|line| !line.starts_with("Vaal") && !line.starts_with("Orb of Scouring"))
            .collect();
        assert_eq!(moves(category(&*bench.audit().await, ORBS)), rest);
    });
}

#[test]
fn all_ticked_moves_are_made_or_none() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        for (kind, bases) in [
            // One that is no change, one of another category, none at all
            (ORBS, &["Vaal Orb", "Divine Orb"][..]),
            (ORBS, &["Vaal Orb", "The Patient"]),
            (ORBS, &[]),
            ("nothing", &["Vaal Orb"]),
        ] {
            let state = bench.apply(&audit, kind, bases).await;
            assert_eq!(state.notice, Some(Notice::Outdated), "{bases:?}");
            assert_eq!(list(&state).unwrap(), audit);
        }
        bench.view(|view| !view.modified && !view.can_undo).await;
    });
}

#[test]
fn a_list_from_before_an_edit_or_new_prices_is_not_applied() {
    run(async {
        let (mut bench, old) = Bench::ready(Game::Poe1).await;
        // The edit is on its way to the editor when the user clicks
        bench.edit(restyle(&opened(Game::Poe1)));
        let state = bench.apply(&old, ORBS, &["Vaal Orb"]).await;
        assert_eq!(state.notice, Some(Notice::Outdated));
        let current = bench.audit().await;
        assert!(!Arc::ptr_eq(&current, &old), "it is compared again");
        assert_eq!(moves(category(&current, ORBS)), moves(category(&old, ORBS)));

        // The same for prices that changed since
        let dear = |line: &mut PriceLine| line.value *= 1.01;
        bench.prices.set(Some(adjusted(&book(Game::Poe1), dear)));
        let new = bench
            .until(|audit| list(audit).is_some_and(|list| list.fetched_at > current.fetched_at))
            .await;
        let state = bench.apply(&current, ORBS, &["Vaal Orb"]).await;
        assert_eq!(state.notice, Some(Notice::Outdated));
        let new = list(&new).unwrap();
        let state = bench.apply(&new, ORBS, &["Vaal Orb"]).await;
        assert_eq!(state.notice, Some(Notice::Applied(1)));
    });
}

#[test]
fn a_refusal_outlives_the_edit_that_caused_it() {
    run(async {
        let (mut bench, _) = Bench::ready(Game::Poe1).await;
        bench.restyle().await;
        for round in 0..20 {
            // Until the list is about the newest edit
            tokio::time::sleep(Duration::from_secs(1)).await;
            let audit = bench.audit().await;
            bench.edit(match round % 2 {
                0 => FilterAction::Undo,
                _ => FilterAction::Redo,
            });
            // The editor makes the edit on another thread, so that the audit
            // finds it together with the click; which it sees first is random
            for _ in 0..5 {
                tokio::task::yield_now().await;
            }
            std::thread::sleep(Duration::from_millis(5));
            let state = bench.apply(&audit, ORBS, &["Vaal Orb"]).await;
            assert_eq!(state.notice, Some(Notice::Outdated), "round {round}");
        }
    });
}

#[test]
fn prices_that_changed_unnoticed_stop_the_moves() {
    run(async {
        let (mut bench, old) = Bench::ready(Game::Poe1).await;
        let cheap = adjusted(&book(Game::Poe1), |line| {
            if line.name == "Vaal Orb" {
                (line.value, line.typical) = (0.001, Some(0.001));
            }
        });
        bench.prices.set(Some(cheap));
        assert!(Arc::ptr_eq(&list(&bench.now()).unwrap(), &old));
        let state = bench.apply(&old, ORBS, &["Vaal Orb"]).await;
        assert_eq!(state.notice, Some(Notice::Outdated));
        let new = moves(category(&*bench.audit().await, ORBS));
        assert!(new.contains(&"Vaal Orb T3>T4".to_owned()), "{new:?}");
        bench.view(|view| !view.modified && !view.can_undo).await;
    });
}

#[test]
fn moves_that_wait_for_the_prices_say_so() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        bench.prices.open.send_replace(false);
        let apply = Request::Apply {
            game: Game::Poe1,
            audit: Arc::clone(&audit),
            kind: ORBS.to_owned(),
            bases: vec!["Vaal Orb".to_owned()],
        };
        bench.send(apply).await;
        let state = bench.until(|state| state.busy).await;
        assert_eq!((state.answered, state.notice), (0, None));
        // Until the answer, nothing says that the list can be applied again
        let mut updates = bench.core.audit.clone();
        updates.borrow_and_update();
        bench.prices.open.send_replace(true);
        loop {
            updates.changed().await.unwrap();
            let state = updates.borrow_and_update().get(Game::Poe1).clone();
            assert!(state.busy || state.answered > 0, "{state:?}");
            if state.answered > 0 {
                break;
            }
        }
        assert_eq!(bench.answer().await.notice, Some(Notice::Applied(1)));
    });
}

#[test]
fn moves_wait_for_fresh_prices() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        *bench.prices.fetched_at.lock().unwrap() = Some(audit.fetched_at);
        let state = bench.until(|state| state.busy).await;
        // The list stays on screen while the pricing service replaces them
        assert!(Arc::ptr_eq(&list(&state).unwrap(), &audit));
        let apply = Request::Apply {
            game: Game::Poe1,
            audit: Arc::clone(&audit),
            kind: ORBS.to_owned(),
            bases: vec!["Vaal Orb".to_owned()],
        };
        bench.send(apply).await;
        let state = bench.until(|state| state.answered > 0).await;
        assert_eq!(state.notice, Some(Notice::Outdated));
        let view = bench.core.filter.borrow().get(Game::Poe1).cloned().unwrap();
        assert!(!view.modified);
    });
}

#[test]
fn an_answer_is_not_lost_when_the_tab_changes_with_it() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        bench.apply(&audit, ORBS, &["Vaal Orb"]).await;
        // Which of the two the audit sees first is random
        for round in 0..20 {
            bench.core.filter.borrow_and_update();
            let answered = bench.now().answered;
            bench.send(Request::Undo(Game::Poe1)).await;
            bench.core.filter.changed().await.unwrap();
            bench.show(round % 2 == 1);
            let state = bench.until(|state| state.answered > answered).await;
            assert_eq!(state.notice, Some(Notice::Restored(1)));
            bench.edit(FilterAction::Redo);
            bench.until(|state| state.undo.is_some()).await;
        }
    });
}

#[test]
fn undo_takes_back_only_what_the_audit_did() {
    run(async {
        let (mut bench, audit) = Bench::ready(Game::Poe1).await;
        assert_eq!(bench.undo().await.notice, Some(Notice::Outdated));

        let state = bench.apply(&audit, ORBS, &["Vaal Orb"]).await;
        assert_eq!(undone_kind(&state), Some(ORBS));
        bench.restyle().await;
        let state = bench.until(|audit| audit.undo.is_none()).await;
        assert_eq!(state.notice, None, "the filter moved on");
        assert_eq!(bench.undo().await.notice, Some(Notice::Outdated));

        // Once that edit is undone, the moves are the latest step again
        bench.edit(FilterAction::Undo);
        let state = bench.until(|audit| audit.undo.is_some()).await;
        assert_eq!(undone_kind(&state), Some(ORBS));
        assert_eq!(bench.undo().await.notice, Some(Notice::Restored(1)));
        bench.view(|view| !view.modified).await;
    });
}

#[test]
fn moves_keep_the_other_unsaved_edits_and_a_changed_file() {
    run(async {
        let (mut bench, old) = Bench::ready(Game::Poe1).await;
        bench.restyle().await;
        let newer = |state: &GameAudit| list(state).is_some_and(|list| !Arc::ptr_eq(&list, &old));
        bench.until(newer).await;
        let audit = bench.audit().await;
        let state = bench.apply(&audit, ORBS, &["Vaal Orb"]).await;
        assert_eq!(state.notice, Some(Notice::Applied(1)));
        // Another program writes the file before the user saves
        let theirs = format!("{}\n# theirs\n", filter(Game::Poe1));
        fs::write(bench.path(), &theirs).unwrap();
        bench.edit(FilterAction::Save);
        let noticed = bench.core.filter.wait_for(|state| {
            state
                .get(Game::Poe1)
                .is_some_and(|view| view.notice.is_some())
        });
        let state = timeout(Duration::from_secs(5), noticed)
            .await
            .unwrap()
            .unwrap();
        assert!(state.get(Game::Poe1).unwrap().modified);
        drop(state);
        assert_eq!(bench.on_disk(), theirs);
        assert_eq!(bench.undo().await.notice, Some(Notice::Restored(1)));
        let view = bench.core.filter.borrow().get(Game::Poe1).cloned().unwrap();
        assert!(view.modified, "the other edit is still there");
    });
}

#[test]
fn a_tier_that_loses_every_item_keeps_its_rule_as_a_comment() {
    let text = r#"Show # $type->orbs $tier->t1
	BaseType == "Divine Orb" "Mirror of Kalandra"
Show # $type->orbs $tier->t2
	BaseType == "Sacred Orb"
Show # $type->orbs $tier->t3
	BaseType == "Vaal Orb" "Orb of Alchemy" "Regal Orb"
"#;
    run(async {
        let prices = adjusted(&book(Game::Poe1), |line| {
            if line.name == "Sacred Orb" {
                (line.value, line.typical) = (0.01, Some(0.01));
            }
        });
        let mut bench = Bench::start(Game::Poe1, text, Some(prices));
        bench.show(true);
        let audit = bench.audit().await;
        let bases = all(&audit, "orbs");
        assert_eq!(bases, ["Sacred Orb"]);
        let state = bench.apply(&audit, "orbs", &bases).await;
        assert_eq!(state.notice, Some(Notice::Applied(1)));
        let saved = bench.saved().await;
        let document = sift_filter::Document::parse(saved, Game::Poe1);
        assert_eq!(
            document.blocks().count(),
            2,
            "no rule without names is left"
        );
        assert_eq!(bench.undo().await.notice, Some(Notice::Restored(1)));
        assert_eq!(bench.saved().await, text);
    });
}
