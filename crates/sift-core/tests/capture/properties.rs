//! The capture policy as properties over backend behaviour
use std::time::Duration;

use proptest::prelude::*;
use sift_core::capture::{CaptureConfig, CaptureOutcome, Failure, Refusal};
use sift_platform_api::{HotkeyId, PlatformError};

use crate::{Call, FOREIGN, Happening, ITEM, Inject, MAIN, Sim, USER_TEXT, World, copied_text};

/// Backend behaviour for one press
#[derive(Clone, Debug)]
struct Scenario {
    sequenced: bool,
    saved: Option<&'static str>,
    save_busy: u8,
    read_busy: u8,
    write_busy: u8,
    inject: Inject,
    /// When the game's copy lands, or a stale notification arrives
    response: Option<(u64, Happening)>,
    /// Cancels, the later ones landing while settling
    cancels: Vec<u64>,
    /// Unfocused presses while the flow runs
    extra: Vec<u64>,
    /// When a replay of the main press arrives
    replay: Option<u64>,
    timeout: u64,
    settle: u64,
    restore: bool,
}

/// What answers the keystroke: the game's copy, a stale notification or
/// another application's copy
fn response() -> impl Strategy<Value = Happening> {
    prop_oneof![
        6 => Just(Happening::Copy),
        1 => Just(Happening::Stale),
        1 => Just(Happening::Foreign),
    ]
}

fn scenario() -> impl Strategy<Value = Scenario> {
    (
        (
            any::<bool>(),
            prop_oneof![Just(None), Just(Some(USER_TEXT)), Just(Some(ITEM))],
            0..=6_u8,
            0..=6_u8,
            0..=6_u8,
            prop_oneof![
                4 => Just(Inject::Ok),
                1 => Just(Inject::NotFocused),
                1 => Just(Inject::FailsAfterSending),
            ],
        ),
        (
            proptest::option::weighted(0.85, (0..=700_u64, response())),
            proptest::collection::vec(0..=700_u64, 0..=2),
            proptest::collection::vec(0..=1_500_u64, 0..=3),
            proptest::option::weighted(0.2, 0..=1_500_u64),
            100..=600_u64,
            0..=500_u64,
            proptest::bool::weighted(0.8),
        ),
    )
        .prop_map(
            |(
                (sequenced, saved, save_busy, read_busy, write_busy, inject),
                (response, cancels, extra, replay, timeout, settle, restore),
            )| Scenario {
                sequenced,
                saved,
                save_busy,
                read_busy,
                write_busy,
                inject,
                response,
                cancels,
                extra,
                replay,
                timeout,
                settle,
                restore,
            },
        )
}

fn simulate(scenario: &Scenario) -> Sim {
    let config = CaptureConfig {
        timeout: Duration::from_millis(scenario.timeout),
        settle: Duration::from_millis(scenario.settle),
        restore: scenario.restore,
        ..CaptureConfig::default()
    };
    let mut world = World::new(scenario.sequenced, scenario.saved);
    world.busy_reads = scenario.save_busy;
    world.busy_writes = scenario.write_busy;
    world.busy_after_copy = scenario.read_busy;
    world.inject = scenario.inject;
    let mut sim = Sim::new(config, world);
    if let Some((at, response)) = scenario.response {
        sim.at(at, response);
    }
    for at in &scenario.cancels {
        sim.at(*at, Happening::Cancel);
    }
    let mut extra = scenario.extra.clone();
    extra.sort_unstable();
    for (sequence, at) in (2..).zip(extra) {
        sim.at(
            at,
            Happening::Press {
                hotkey: HotkeyId(2),
                sequence,
            },
        );
    }
    if let Some(at) = scenario.replay {
        sim.at(
            at,
            Happening::Press {
                hotkey: HotkeyId(3),
                sequence: 1,
            },
        );
    }
    sim.run(true);
    sim
}

/// Checks that hold whatever the backend does
fn check_always(scenario: &Scenario, sim: &Sim) -> Result<(), TestCaseError> {
    let world = sim.backend.world();
    prop_assert!(world.injections() <= 1, "one keystroke per press at most");
    let next = world.calls.iter().skip(1).map(Some).chain([None]);
    for (call, next) in world.calls.iter().zip(next) {
        if matches!(call, Call::Inject(_)) {
            prop_assert_eq!(
                next,
                Some(&Call::Release),
                "release right after the keystroke"
            );
        }
    }
    prop_assert!(!world.held, "modifiers released");
    prop_assert!(sim.flow.is_idle());
    prop_assert_eq!(sim.outcomes_of(MAIN).len(), 1);
    prop_assert_eq!(sim.outcomes_of(HotkeyId(2)).len(), scenario.extra.len());
    for outcome in sim.outcomes_of(HotkeyId(2)) {
        prop_assert!(matches!(
            outcome,
            CaptureOutcome::Refused(Refusal::Busy | Refusal::GameNotFocused)
        ));
    }
    let replays = sim.outcomes_of(HotkeyId(3));
    prop_assert_eq!(replays.len(), usize::from(scenario.replay.is_some()));
    for outcome in replays {
        prop_assert!(matches!(
            outcome,
            CaptureOutcome::Refused(Refusal::StalePress)
        ));
    }
    if scenario.save_busy >= CaptureConfig::default().attempts {
        // A cancel can also end the save retries
        prop_assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Refused(Refusal::Clipboard(PlatformError::Busy))
                | CaptureOutcome::Cancelled
        ));
        prop_assert_eq!(world.injections(), 0);
    }
    let writes = world
        .calls
        .iter()
        .any(|call| matches!(call, Call::Write(_)));
    if sim.landed.is_none() {
        prop_assert!(copied_text(sim.outcome()).is_none());
        prop_assert!(!writes, "nothing to put back without a copy");
        let foreign = matches!(scenario.response, Some((_, Happening::Foreign)));
        let expected = if foreign {
            Some(FOREIGN)
        } else {
            scenario.saved
        };
        prop_assert_eq!(world.text.as_deref(), expected, "another copy is kept");
    }
    Ok(())
}

/// The deadline and the end of settling, from the press
fn windows(scenario: &Scenario, injected: Duration) -> (Duration, Duration) {
    let deadline = injected.saturating_add(Duration::from_millis(scenario.timeout));
    let settled = deadline.saturating_add(Duration::from_millis(scenario.settle));
    (deadline, settled)
}

/// Checks on what the press reported
fn check_outcome(scenario: &Scenario, sim: &Sim) -> Result<(), TestCaseError> {
    let Some(injected) = sim.injected else {
        return Ok(());
    };
    let (deadline, _) = windows(scenario, injected);
    let cancel = scenario
        .cancels
        .iter()
        .min()
        .copied()
        .map(Duration::from_millis);
    if let Some(text) = copied_text(sim.outcome()) {
        prop_assert_eq!(text, ITEM);
        prop_assert!(
            sim.landed.is_some_and(|at| at <= deadline),
            "copied only in time"
        );
    }
    let attempts = CaptureConfig::default().attempts;
    let reads_ok = if scenario.sequenced {
        scenario.read_busy == 0
    } else {
        scenario.read_busy < attempts
    };
    let in_time = sim.landed.filter(|at| *at <= deadline);
    match (scenario.inject, in_time) {
        (Inject::NotFocused, _) => prop_assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Refused(Refusal::GameNotFocused)
        )),
        (Inject::FailsAfterSending, _) => prop_assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Failed(Failure::Inject(_))
        )),
        (Inject::Ok, Some(at)) if cancel.is_none_or(|cancel| cancel >= at) => {
            // A cancel can still land while a busy read is retried
            let cancelled = scenario.read_busy > 0
                && cancel.is_some()
                && matches!(sim.outcome(), CaptureOutcome::Cancelled);
            if reads_ok && !cancelled {
                prop_assert!(copied_text(sim.outcome()).is_some(), "{:?}", sim.outcome());
            }
        }
        (Inject::Ok, _) if cancel.is_some_and(|cancel| cancel <= deadline) => {
            prop_assert!(matches!(sim.outcome(), CaptureOutcome::Cancelled));
        }
        (Inject::Ok, _) => prop_assert!(matches!(
            sim.outcome(),
            CaptureOutcome::Failed(Failure::Timeout)
        )),
    }
    Ok(())
}

/// Checks that the user's clipboard comes back
fn check_restore(scenario: &Scenario, sim: &Sim) -> Result<(), TestCaseError> {
    let (Some(injected), Some(landed), Some(saved)) = (sim.injected, sim.landed, scenario.saved)
    else {
        return Ok(());
    };
    let (_, settled) = windows(scenario, injected);
    // Settling outlives any cancel, so only busy polls can miss a late copy
    // The restore needs a read showing the game's text
    let detected = if scenario.sequenced {
        scenario.read_busy == 0
    } else {
        scenario.read_busy < CaptureConfig::default().attempts
    };
    if !scenario.restore || !detected || landed > settled {
        return Ok(());
    }
    let world = sim.backend.world();
    if scenario.write_busy >= CaptureConfig::default().attempts {
        prop_assert_eq!(sim.restore_failures, 1);
        prop_assert_eq!(world.text.as_deref(), Some(ITEM));
    } else {
        prop_assert_eq!(sim.restore_failures, 0);
        prop_assert_eq!(world.text.as_deref(), Some(saved));
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn captures_follow_the_policy(scenario in scenario()) {
        let sim = simulate(&scenario);
        check_always(&scenario, &sim)?;
        check_outcome(&scenario, &sim)?;
        check_restore(&scenario, &sim)?;
    }
}
