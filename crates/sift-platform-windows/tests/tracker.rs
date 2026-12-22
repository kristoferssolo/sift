//! The game window tracker against a fake desktop
#![cfg(test)]

use std::collections::BTreeMap;

use sift_platform_api::{
    LogicalRect, OutputId, PhysicalRect, Placement, PlatformEvent, WindowEvent,
};
use sift_platform_windows::{
    classify::GAME_CLASS,
    geometry::Monitor,
    tracker::{Desktop, Geometry, Identity, RawWindow, Signal, Tracker},
};

const GAME: RawWindow = RawWindow(0x100);
const EDITOR: RawWindow = RawWindow(0x200);
const OVERLAY: RawWindow = RawWindow(0x300);

const SCREEN: Monitor = Monitor {
    id: OutputId(0),
    physical: PhysicalRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    },
    dpi: 96,
};

const WINDOWED: PhysicalRect = PhysicalRect {
    x: 100,
    y: 50,
    width: 1280,
    height: 720,
};

#[derive(Default)]
struct FakeDesktop {
    foreground: Option<RawWindow>,
    windows: BTreeMap<RawWindow, (Identity, Option<PhysicalRect>)>,
}

impl FakeDesktop {
    fn with_game() -> Self {
        let mut desktop = Self::default();
        desktop.add(
            GAME,
            identity(GAME_CLASS, "Path of Exile 2", 7),
            Some(WINDOWED),
        );
        desktop.add(EDITOR, identity("Notepad", "notes.txt", 8), Some(WINDOWED));
        let mut own = identity("SiftOverlay", "Sift", 9);
        own.own = true;
        desktop.add(OVERLAY, own, Some(SCREEN.physical));
        desktop
    }

    fn add(&mut self, window: RawWindow, identity: Identity, client: Option<PhysicalRect>) {
        self.windows.insert(window, (identity, client));
    }

    fn set_client(&mut self, window: RawWindow, client: Option<PhysicalRect>) {
        if let Some(entry) = self.windows.get_mut(&window) {
            entry.1 = client;
        }
    }
}

impl Desktop for FakeDesktop {
    fn foreground(&mut self) -> Option<RawWindow> {
        self.foreground
    }

    fn identify(&mut self, window: RawWindow) -> Option<Identity> {
        self.windows
            .get(&window)
            .map(|(identity, _)| identity.clone())
    }

    fn geometry(&mut self, window: RawWindow) -> Option<Geometry> {
        let client = self.windows.get(&window)?.1?;
        Some(Geometry {
            client,
            monitor: SCREEN,
        })
    }

    fn is_minimized(&mut self, window: RawWindow) -> bool {
        self.windows
            .get(&window)
            .is_some_and(|(_, client)| client.is_none())
    }

    fn monitors(&mut self) -> Vec<Monitor> {
        vec![SCREEN]
    }
}

fn identity(class: &str, title: &str, thread: u32) -> Identity {
    Identity {
        class: class.into(),
        title: title.into(),
        executable: Some("PathOfExile_x64.exe".into()),
        thread,
        process: thread.saturating_add(1000),
        own: false,
        hung: false,
    }
}

fn exact(rect: PhysicalRect) -> Placement {
    Placement::Exact {
        rect: LogicalRect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        },
        output: Some(OutputId(0)),
    }
}

const fn window_event(event: WindowEvent) -> PlatformEvent {
    PlatformEvent::Window(event)
}

fn focus(window: RawWindow, focused: bool) -> PlatformEvent {
    window_event(WindowEvent::Focus {
        window: window.id(),
        focused,
    })
}

fn run(tracker: &mut Tracker, desktop: &mut FakeDesktop, signals: &[Signal]) -> Vec<PlatformEvent> {
    let mut out = Vec::new();
    for signal in signals {
        tracker.handle(*signal, desktop, &mut out);
    }
    out
}

fn focus_to(
    desktop: &mut FakeDesktop,
    tracker: &mut Tracker,
    window: RawWindow,
) -> Vec<PlatformEvent> {
    desktop.foreground = Some(window);
    run(tracker, desktop, &[Signal::Foreground(window)])
}

fn attached(placement: Placement, fullscreen: bool) -> PlatformEvent {
    window_event(WindowEvent::Attached {
        window: GAME.id(),
        title: "Path of Exile 2".into(),
        placement,
        fullscreen: Some(fullscreen),
    })
}

#[test]
fn focusing_the_game_attaches_it_with_outputs_first() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    let events = focus_to(&mut desktop, &mut tracker, GAME);
    assert_eq!(
        events,
        [
            PlatformEvent::Outputs(vec![SCREEN.output().unwrap()]),
            attached(exact(WINDOWED), false),
            focus(GAME, true),
        ]
    );
    assert_eq!(tracker.hooks().game_thread, Some(7));
    assert_eq!(tracker.game(), Some((GAME, 1007)));
    assert!(tracker.scope());
}

#[test]
fn alt_tab_blurs_and_refocuses_without_reattaching() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    assert_eq!(
        focus_to(&mut desktop, &mut tracker, EDITOR),
        [focus(GAME, false)]
    );
    assert!(!tracker.scope());
    assert_eq!(tracker.hooks().foreground_thread, Some(8));
    assert_eq!(
        focus_to(&mut desktop, &mut tracker, GAME),
        [focus(GAME, true)]
    );
}

#[test]
fn a_sift_window_in_front_keeps_hotkeys_in_scope() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    assert_eq!(
        focus_to(&mut desktop, &mut tracker, OVERLAY),
        [focus(GAME, false)]
    );
    assert!(tracker.scope());
}

#[test]
fn a_false_positive_foreground_event_is_ignored_until_the_tick() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    desktop.foreground = Some(EDITOR);
    assert_eq!(
        run(&mut tracker, &mut desktop, &[Signal::Foreground(GAME)]),
        []
    );
    desktop.foreground = Some(GAME);
    let events = run(&mut tracker, &mut desktop, &[Signal::Tick]);
    assert_eq!(events.last(), Some(&focus(GAME, true)));
}

#[test]
fn moves_report_placement_and_fullscreen_changes_once() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    desktop.set_client(GAME, Some(SCREEN.physical));
    assert_eq!(
        run(
            &mut tracker,
            &mut desktop,
            &[Signal::Location(GAME), Signal::Location(GAME)]
        ),
        [
            window_event(WindowEvent::Moved {
                window: GAME.id(),
                placement: exact(SCREEN.physical),
            }),
            window_event(WindowEvent::Fullscreen {
                window: GAME.id(),
                fullscreen: true,
            }),
        ]
    );
    assert_eq!(
        run(&mut tracker, &mut desktop, &[Signal::Location(EDITOR)]),
        []
    );
}

#[test]
fn minimise_and_restore_report_and_resync() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    desktop.set_client(GAME, None);
    desktop.foreground = Some(EDITOR);
    let minimized = run(
        &mut tracker,
        &mut desktop,
        &[
            Signal::MinimizeStart(GAME),
            Signal::Location(GAME),
            Signal::Foreground(EDITOR),
        ],
    );
    assert_eq!(
        minimized,
        [
            window_event(WindowEvent::Minimized {
                window: GAME.id(),
                minimized: true,
            }),
            focus(GAME, false),
        ]
    );
    desktop.set_client(GAME, Some(SCREEN.physical));
    desktop.foreground = Some(GAME);
    let restored = run(&mut tracker, &mut desktop, &[Signal::MinimizeEnd(GAME)]);
    assert_eq!(
        restored,
        [
            window_event(WindowEvent::Minimized {
                window: GAME.id(),
                minimized: false,
            }),
            window_event(WindowEvent::Moved {
                window: GAME.id(),
                placement: exact(SCREEN.physical),
            }),
            window_event(WindowEvent::Fullscreen {
                window: GAME.id(),
                fullscreen: true,
            }),
            focus(GAME, true),
        ]
    );
}

#[test]
fn destroying_the_focused_game_blurs_then_detaches() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    assert_eq!(
        run(&mut tracker, &mut desktop, &[Signal::Destroyed(GAME)]),
        [
            focus(GAME, false),
            window_event(WindowEvent::Detached { window: GAME.id() }),
        ]
    );
    assert_eq!(tracker.hooks().game_thread, None);
}

#[test]
fn the_tick_detaches_a_game_whose_destroy_event_was_missed() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    desktop.windows.remove(&GAME);
    desktop.foreground = None;
    assert_eq!(
        run(&mut tracker, &mut desktop, &[Signal::Tick]),
        [
            focus(GAME, false),
            window_event(WindowEvent::Detached { window: GAME.id() }),
        ]
    );
}

#[test]
fn a_window_renamed_into_the_game_attaches_and_renamed_away_detaches() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    desktop.add(GAME, identity(GAME_CLASS, "Loading", 7), Some(WINDOWED));
    assert_eq!(focus_to(&mut desktop, &mut tracker, GAME), []);
    desktop.add(
        GAME,
        identity(GAME_CLASS, "Path of Exile 2", 7),
        Some(WINDOWED),
    );
    let events = run(&mut tracker, &mut desktop, &[Signal::NameChanged(GAME)]);
    assert_eq!(events.last(), Some(&focus(GAME, true)));
    desktop.add(
        GAME,
        identity(GAME_CLASS, "Crash report", 7),
        Some(WINDOWED),
    );
    assert_eq!(
        run(&mut tracker, &mut desktop, &[Signal::NameChanged(GAME)]),
        [
            focus(GAME, false),
            window_event(WindowEvent::Detached { window: GAME.id() }),
        ]
    );
}

#[test]
fn a_running_game_is_discovered_unfocused_and_minimised() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    desktop.set_client(GAME, None);
    desktop.foreground = Some(EDITOR);
    let events = run(
        &mut tracker,
        &mut desktop,
        &[Signal::Candidate(EDITOR), Signal::Candidate(GAME)],
    );
    assert_eq!(
        events,
        [
            PlatformEvent::Outputs(vec![SCREEN.output().unwrap()]),
            window_event(WindowEvent::Attached {
                window: GAME.id(),
                title: "Path of Exile 2".into(),
                placement: Placement::Unknown,
                fullscreen: None,
            }),
            window_event(WindowEvent::Minimized {
                window: GAME.id(),
                minimized: true,
            }),
        ]
    );
    assert!(!tracker.scope());
}

#[test]
fn hung_windows_change_nothing() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    let mut ghost = identity("Ghost", "Path of Exile 2 (Not Responding)", 7);
    ghost.hung = true;
    desktop.add(EDITOR, ghost, None);
    assert_eq!(focus_to(&mut desktop, &mut tracker, EDITOR), []);
}

#[test]
fn a_second_game_window_replaces_the_first() {
    let (mut desktop, mut tracker) = (FakeDesktop::with_game(), Tracker::default());
    focus_to(&mut desktop, &mut tracker, GAME);
    let second = RawWindow(0x400);
    desktop.add(
        second,
        identity(GAME_CLASS, "Path of Exile", 11),
        Some(WINDOWED),
    );
    let events = focus_to(&mut desktop, &mut tracker, second);
    assert_eq!(
        events.get(..2),
        Some(
            [
                focus(GAME, false),
                window_event(WindowEvent::Detached { window: GAME.id() }),
            ]
            .as_slice()
        )
    );
    assert_eq!(events.last(), Some(&focus(second, true)));
    assert_eq!(tracker.hooks().game_thread, Some(11));
}
