//! The capture policy on a fake clock, exhaustively over response times and
//! in named scenarios
use std::time::Duration;

use sift_core::capture::{
    Action, CaptureConfig, CaptureEvent, CaptureOutcome, CopyHint, Failure, Input, Refusal,
};
use sift_platform_api::{ClipboardAccess, Feature, HotkeyId, Injection, PlatformError};

use crate::{
    Call, FOREIGN, Happening, ITEM, MAIN, Sim, USER_TEXT, World, context, copied_text, press,
};

fn sim(sequenced: bool) -> Sim {
    Sim::new(
        CaptureConfig::default(),
        World::new(sequenced, Some(USER_TEXT)),
    )
}

#[test]
fn responses_from_0_to_700_ms_count_until_the_deadline() {
    let timeout = CaptureConfig::default().timeout;
    for sequenced in [true, false] {
        for millis in 0..=700 {
            let mut sim = sim(sequenced);
            sim.at(millis, Happening::Copy);
            sim.run(true);
            let world = sim.backend.world();
            let on_time = Duration::from_millis(millis) <= timeout;
            match sim.outcome() {
                CaptureOutcome::Copied(captured) => {
                    assert!(on_time, "{sequenced} {millis}");
                    assert_eq!(captured.text, ITEM);
                    assert_eq!(captured.hint, Some(CopyHint::LooksBasic));
                }
                CaptureOutcome::Failed(Failure::Timeout) => assert!(!on_time, "{millis}"),
                other => panic!("{sequenced} {millis}: {other:?}"),
            }
            assert_eq!(world.injections(), 1);
            assert_eq!(world.calls[0], Call::Read, "the clipboard is saved first");
            assert_eq!(world.calls[1], Call::Inject(Injection::CopyItemAdvanced));
            assert_eq!(world.calls[2], Call::Release);
            assert_eq!(
                world.text.as_deref(),
                Some(USER_TEXT),
                "{sequenced} {millis}"
            );
            assert!(!world.held);
        }
    }
}

#[test]
fn a_missing_response_times_out_without_touching_the_clipboard() {
    for sequenced in [true, false] {
        let mut sim = sim(sequenced);
        sim.run(true);
        assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Failed(Failure::Timeout)
        ));
        let world = sim.backend.world();
        assert_eq!(world.injections(), 1);
        assert!(
            !world
                .calls
                .iter()
                .any(|call| matches!(call, Call::Write(_)))
        );
        assert!(sim.flow.is_idle());
    }
}

#[test]
fn stale_notifications_never_count_as_a_copy() {
    for sequenced in [true, false] {
        let mut sim = sim(sequenced);
        sim.at(10, Happening::Stale);
        sim.at(200, Happening::Stale);
        sim.run(true);
        assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Failed(Failure::Timeout)
        ));
        assert_eq!(sim.backend.world().text.as_deref(), Some(USER_TEXT));
    }
}

#[test]
fn an_unfocused_game_gets_no_keystroke_and_no_clipboard_read() {
    let mut sim = sim(true);
    sim.at(50, Happening::Copy);
    sim.run(false);
    assert!(matches!(
        sim.outcome(),
        CaptureOutcome::Refused(Refusal::GameNotFocused)
    ));
    assert_eq!(sim.backend.world().calls, []);
}

#[test]
fn backends_that_cannot_capture_are_refused_up_front() {
    let mut no_injection = context(true, true);
    no_injection.capabilities.injection = false;
    let mut focused_clipboard = context(true, true);
    focused_clipboard.capabilities.clipboard = ClipboardAccess::Focused;
    for (context, feature) in [
        (no_injection, Feature::Injection),
        (focused_clipboard, Feature::Clipboard),
    ] {
        let mut sim = sim(true);
        sim.flow.press(press(MAIN, 1), context);
        let action = sim.flow.next_action();
        assert!(matches!(&action, Some(Action::Emit(_))), "{action:?}");
        assert!(sim.flow.is_idle());
        assert!(matches!(
            action,
            Some(Action::Emit(CaptureEvent::Finished {
                outcome: CaptureOutcome::Refused(Refusal::Unsupported(f)),
                ..
            })) if f == feature
        ));
    }
}

#[test]
fn a_replayed_or_overlapping_press_never_sends_a_second_keystroke() {
    let mut sim = sim(false);
    sim.at(
        20,
        Happening::Press {
            hotkey: HotkeyId(2),
            sequence: 1,
        },
    );
    sim.at(
        30,
        Happening::Press {
            hotkey: HotkeyId(3),
            sequence: 2,
        },
    );
    sim.at(100, Happening::Copy);
    sim.run(true);
    assert!(copied_text(sim.outcome()).is_some());
    assert!(matches!(
        sim.outcomes_of(HotkeyId(2))[..],
        [CaptureOutcome::Refused(Refusal::StalePress)]
    ));
    assert!(matches!(
        sim.outcomes_of(HotkeyId(3))[..],
        [CaptureOutcome::Refused(Refusal::Busy)]
    ));
    assert_eq!(sim.backend.world().injections(), 1);
}

#[test]
fn a_late_copy_is_replaced_by_the_user_text() {
    let config = CaptureConfig::default();
    for sequenced in [true, false] {
        let mut sim = sim(sequenced);
        let late = config.timeout + config.settle / 2;
        sim.at(late.as_millis().try_into().unwrap(), Happening::Copy);
        sim.run(true);
        assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Failed(Failure::Timeout)
        ));
        let world = sim.backend.world();
        assert_eq!(world.text.as_deref(), Some(USER_TEXT), "{sequenced}");
        assert!(world.calls.contains(&Call::Write(USER_TEXT.into())));
    }
}

#[test]
fn another_application_copying_never_counts_and_is_kept() {
    for sequenced in [true, false] {
        let mut sim = sim(sequenced);
        sim.at(100, Happening::Foreign);
        sim.run(true);
        assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Failed(Failure::Timeout)
        ));
        let world = sim.backend.world();
        assert_eq!(world.text.as_deref(), Some(FOREIGN), "{sequenced}");
        assert!(
            !world
                .calls
                .iter()
                .any(|call| matches!(call, Call::Write(_)))
        );
    }
}

#[test]
fn a_copy_noticed_after_the_deadline_times_out_and_is_replaced() {
    let late = CaptureConfig::default().timeout + Duration::from_millis(100);
    for sequenced in [true, false] {
        let mut sim = sim(sequenced);
        sim.flow.press(press(MAIN, 1), context(sequenced, true));
        sim.drive();
        // The task stalls past the deadline; the game copied meanwhile
        sim.backend.lock().game_copies(ITEM);
        sim.now = sim.base + late;
        sim.drive();
        sim.flow.handle(Input::Timer, sim.now);
        sim.drive();
        assert!(
            matches!(sim.outcome(), CaptureOutcome::Failed(Failure::Timeout)),
            "{sequenced}: {:?}",
            sim.outcome()
        );
        assert_eq!(sim.backend.world().text.as_deref(), Some(USER_TEXT));
        assert!(sim.flow.is_idle());
    }
}

#[test]
fn a_late_game_notice_never_restores_over_a_newer_foreign_copy() {
    let config = CaptureConfig::default();
    let timeout = config.timeout;
    let flags = [true, false];
    for (sequenced, settling, busy) in flags.into_iter().flat_map(|a| {
        flags
            .into_iter()
            .flat_map(move |b| flags.map(|c| (a, b, c)))
    }) {
        let mut sim = sim(sequenced);
        sim.flow.press(press(MAIN, 1), context(sequenced, true));
        sim.drive();
        if settling {
            sim.now = sim.base + timeout;
            sim.flow.handle(Input::Timer, sim.now);
            sim.drive();
        }
        // Both copies land before either notification is handled
        sim.backend.lock().game_copies(ITEM);
        sim.backend.lock().foreign_copies(FOREIGN);
        if busy {
            // Nor when the owner cannot be read at all
            sim.backend.lock().busy_reads = config.attempts;
        }
        sim.now = sim.base + timeout + Duration::from_millis(100);
        sim.drive();
        while let Some(at) = sim.flow.wake_at() {
            sim.now = sim.now.max(at);
            sim.flow.handle(Input::Timer, sim.now);
            sim.drive();
        }
        let case = format!("sequenced {sequenced}, settling {settling}, busy {busy}");
        assert!(
            matches!(sim.outcome(), CaptureOutcome::Failed(Failure::Timeout)),
            "{case}: {:?}",
            sim.outcome()
        );
        let world = sim.backend.world();
        assert_eq!(world.text.as_deref(), Some(FOREIGN), "{case}");
        assert!(
            !world
                .calls
                .iter()
                .any(|call| matches!(call, Call::Write(_)))
        );
        assert!(sim.flow.is_idle());
    }
}

#[test]
fn repeated_cancels_still_restore_a_late_copy() {
    for sequenced in [true, false] {
        let mut sim = sim(sequenced);
        sim.at(50, Happening::Cancel);
        sim.at(100, Happening::Cancel);
        sim.at(150, Happening::Copy);
        sim.run(true);
        assert!(matches!(sim.outcome(), CaptureOutcome::Cancelled));
        let world = sim.backend.world();
        assert_eq!(world.text.as_deref(), Some(USER_TEXT), "{sequenced}");
    }
}

#[test]
fn turning_advanced_copy_off_sends_ctrl_c_and_explains_the_basic_copy() {
    let config = CaptureConfig {
        advanced: false,
        ..CaptureConfig::default()
    };
    let mut sim = Sim::new(config, World::new(true, None));
    sim.at(40, Happening::Copy);
    sim.run(true);
    let CaptureOutcome::Copied(captured) = sim.outcome() else {
        panic!("{:?}", sim.outcome());
    };
    assert_eq!(captured.hint, Some(CopyHint::AdvancedUnavailable));
    let world = sim.backend.world();
    assert_eq!(world.calls[1], Call::Inject(Injection::CopyItem));
    // Nothing to put back over the copy when the clipboard held no text
    assert_eq!(world.text.as_deref(), Some(ITEM));
}

#[test]
fn a_clipboard_that_stays_busy_refuses_before_the_keystroke() {
    let mut world = World::new(true, Some(USER_TEXT));
    world.busy_reads = CaptureConfig::default().attempts;
    let mut sim = Sim::new(CaptureConfig::default(), world);
    sim.run(true);
    assert!(matches!(
        sim.outcome(),
        CaptureOutcome::Refused(Refusal::Clipboard(PlatformError::Busy))
    ));
    assert_eq!(sim.backend.world().injections(), 0);
}
