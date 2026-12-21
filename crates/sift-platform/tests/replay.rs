//! Replays the `PoE1` and `PoE2` window lifecycle fixtures through the
//! replay backend and the focus arbiter, and checks the core-facing stream
#![cfg(test)]

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use sift_game::Game;
use sift_platform::{
    FocusArbiter,
    coords::{OutputLayout, output_for_logical},
    replay::{Fixture, ReplayBackend, Timed, play, render},
};
use sift_platform_api::{
    Backend, EventSink, GameWindowId, GameWindowTracker, OutputId, PhysicalRect, Placement,
    PlatformEvent, SinkError, Tracking, WindowEvent,
};

const NAMES: [&str; 5] = [
    "launch-exit",
    "alt-tab",
    "overlay-focus",
    "fullscreen",
    "monitor-move",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn load(game: Game, name: &str, extension: &str) -> Fixture {
    let directory = match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    };
    let path = fixtures()
        .join(directory)
        .join(format!("{name}.{extension}"));
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    Fixture::parse(&text).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

fn replay(game: Game, name: &str) -> Vec<Timed> {
    play(load(game, name, "events"), FocusArbiter::default()).unwrap()
}

fn lines(steps: impl IntoIterator<Item = (Duration, String)>) -> Vec<String> {
    steps
        .into_iter()
        .map(|(at, line)| format!("{} {line}", at.as_millis()))
        .collect()
}

fn every_fixture() -> impl Iterator<Item = (Game, &'static str)> {
    [Game::Poe1, Game::Poe2]
        .into_iter()
        .flat_map(|game| NAMES.into_iter().map(move |name| (game, name)))
}

#[test]
fn each_fixture_produces_its_expected_core_stream() {
    for (game, name) in every_fixture() {
        let actual = lines(replay(game, name).iter().map(|t| (t.at, render(&t.event))));
        let expected = lines(
            load(game, name, "expected")
                .steps
                .iter()
                .map(|step| (step.at, render(&step.event))),
        );
        assert_eq!(actual, expected, "{game} {name}");
    }
}

#[test]
fn attached_titles_name_the_fixtures_game() {
    for (game, name) in every_fixture() {
        for timed in replay(game, name) {
            if let PlatformEvent::Window(WindowEvent::Attached { title, .. }) = timed.event {
                assert_eq!(title.parse::<Game>(), Ok(game), "{name}");
            }
        }
    }
}

/// Per window: focus alternates and starts focused, nothing follows a
/// detach, every attach is detached, and overlay focus never leaks out
#[test]
fn the_core_stream_keeps_its_lifecycle_invariants() {
    for (game, name) in every_fixture() {
        let context = format!("{game} {name}");
        let mut focused: HashMap<GameWindowId, Option<bool>> = HashMap::new();
        let mut detached = Vec::new();
        for timed in replay(game, name) {
            let PlatformEvent::Window(event) = timed.event else {
                assert!(
                    !matches!(timed.event, PlatformEvent::OverlayFocus { .. }),
                    "{context}"
                );
                continue;
            };
            let window = event.window();
            assert!(
                !detached.contains(&window),
                "{context}: {event:?} after detach"
            );
            match event {
                WindowEvent::Attached { .. } => {
                    assert_eq!(focused.insert(window, None), None, "{context}");
                }
                WindowEvent::Focus { focused: now, .. } => {
                    let before = focused.get_mut(&window).unwrap();
                    assert_ne!(*before, Some(now), "{context}: focus repeated");
                    assert!(before.is_some() || now, "{context}: blur before focus");
                    *before = Some(now);
                }
                WindowEvent::Detached { .. } => {
                    let last = focused.remove(&window).unwrap();
                    assert_ne!(last, Some(true), "{context}: detached while focused");
                    detached.push(window);
                }
                WindowEvent::Moved { .. }
                | WindowEvent::Minimized { .. }
                | WindowEvent::Fullscreen { .. } => {
                    assert!(focused.contains_key(&window), "{context}");
                }
            }
        }
        assert!(focused.is_empty(), "{context}: never detached");
    }
}

/// Converts every exact placement in a replay to physical pixels through
/// the output it names, with the layout current at that moment
fn physical_moves(game: Game, name: &str) -> Vec<(OutputId, PhysicalRect)> {
    let mut layouts = Vec::new();
    let mut moves = Vec::new();
    for timed in replay(game, name) {
        match timed.event {
            PlatformEvent::Outputs(outputs) => {
                layouts = outputs.into_iter().filter_map(OutputLayout::new).collect();
            }
            PlatformEvent::Window(
                WindowEvent::Moved {
                    placement: Placement::Exact { rect, output },
                    ..
                }
                | WindowEvent::Attached {
                    placement: Placement::Exact { rect, output },
                    ..
                },
            ) => {
                let layout = layouts
                    .iter()
                    .find(|layout| Some(layout.id()) == output)
                    .unwrap();
                assert_eq!(
                    output_for_logical(&layouts, rect).map(OutputLayout::id),
                    output,
                    "{name}: the named output holds the game"
                );
                moves.push((layout.id(), layout.to_physical(rect).unwrap()));
            }
            _ => {}
        }
    }
    moves
}

#[test]
fn monitor_moves_land_on_each_outputs_physical_pixels() {
    let rect = |x, y, width, height| PhysicalRect {
        x,
        y,
        width,
        height,
    };
    assert_eq!(
        physical_moves(Game::Poe1, "monitor-move"),
        [
            (OutputId(1), rect(0, 0, 1920, 1080)),
            (OutputId(2), rect(1920, 0, 3840, 2160)),
            (OutputId(1), rect(0, 0, 1920, 1080)),
        ]
    );
    // 125% on the left monitor: 100 logical pixels in is 125 physical
    assert_eq!(
        physical_moves(Game::Poe2, "monitor-move"),
        [
            (OutputId(1), rect(100, 100, 1280, 720)),
            (OutputId(2), rect(-1795, 100, 1600, 900)),
        ]
    );
}

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

impl EventSink for Recorder {
    fn push(&self, event: PlatformEvent) -> Result<(), SinkError> {
        self.0.lock().unwrap().push(render(&event));
        Ok(())
    }
}

#[test]
fn the_backend_plays_only_while_started_and_only_what_is_due() {
    let sink = Arc::new(Recorder::default());
    let fixture = load(Game::Poe1, "alt-tab", "events");
    let mut backend = ReplayBackend::new(fixture, sink.clone());
    assert_eq!(backend.capabilities().tracking, Tracking::Exact);
    assert_eq!(backend.advance_to(Duration::from_secs(60)), Ok(0));

    backend.start().unwrap();
    assert_eq!(backend.advance_to(Duration::ZERO), Ok(3));
    assert_eq!(backend.next_at(), Some(Duration::from_millis(2000)));
    assert_eq!(backend.advance_to(Duration::from_millis(5000)), Ok(2));

    backend.stop();
    assert_eq!(backend.advance_to(Duration::from_secs(60)), Ok(0));
    backend.start().unwrap();
    assert_eq!(backend.advance_to(Duration::from_secs(60)), Ok(3));
    assert_eq!(backend.next_at(), None);
    assert_eq!(sink.0.lock().unwrap().len(), 8);
}

#[test]
fn an_event_on_the_deadline_cancels_the_blur() {
    let fixture = Fixture::parse(
        "0 attach 1 unknown unknown Path of Exile\n0 focus 1 on\n10 focus 1 off\n110 focus 1 on\n",
    )
    .unwrap();
    let timeline = play(fixture, FocusArbiter::default()).unwrap();
    let rendered: Vec<_> = timeline.iter().map(|t| render(&t.event)).collect();
    assert_eq!(
        rendered,
        ["attach 1 unknown unknown Path of Exile", "focus 1 on"]
    );
}

#[test]
fn a_longer_grace_period_absorbs_slower_handoffs() {
    let fixture = load(Game::Poe1, "alt-tab", "events");
    let timeline = play(fixture, FocusArbiter::new(Duration::from_secs(5))).unwrap();
    let blurs: Vec<_> = timeline
        .iter()
        .filter(|t| render(&t.event) == "focus 1 off")
        .map(|t| t.at.as_millis())
        .collect();
    // The 3 s alt-tab no longer counts; only the detach blurs
    assert_eq!(blurs, [9000]);
}
