//! `WinEvent` tracking of the fake game (PoC-W1 tracking half)
use sift_platform_api::{GameWindowTracker, Placement, PlatformEvent, WindowEvent};
use sift_platform_windows::WindowsBackend;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_TOP, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};

use crate::{FakeGame, Recorder, focus, hwnd, serial};

fn attached(event: &PlatformEvent, game: &FakeGame) -> Option<(String, Placement)> {
    match event {
        PlatformEvent::Window(WindowEvent::Attached {
            window,
            title,
            placement,
            ..
        }) if *window == game.window.id() => Some((title.clone(), *placement)),
        _ => None,
    }
}

fn focused(event: &PlatformEvent, game: &FakeGame, want: bool) -> Option<()> {
    matches!(
        event,
        PlatformEvent::Window(WindowEvent::Focus { window, focused })
            if *window == game.window.id() && *focused == want
    )
    .then_some(())
}

#[test]
fn attaches_on_focus_follows_moves_and_detaches_on_close() {
    let _serial = serial();
    let sink = Recorder::new();
    let mut backend = WindowsBackend::new(sink.clone()).unwrap();
    backend.start().unwrap();
    let game = FakeGame::spawn(&["--title", "Path of Exile 2", "--rect", "120,80,800,600"]);
    focus(game.window);

    let (title, placement) = sink.expect("attach", |event| attached(event, &game));
    assert_eq!(title, "Path of Exile 2");
    assert!(
        matches!(placement, Placement::Exact { .. }),
        "{placement:?}"
    );
    sink.expect("focus", |event| focused(event, &game, true));
    assert_eq!(backend.game_window(), Some(game.window));

    sink.clear();
    // SAFETY: moving another process's top-level window is allowed
    let moved = unsafe {
        SetWindowPos(
            hwnd(game.window),
            HWND_TOP,
            200,
            160,
            640,
            480,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    };
    assert_ne!(moved, 0);
    let placement = sink.expect("move", |event| match event {
        PlatformEvent::Window(WindowEvent::Moved { window, placement })
            if *window == game.window.id() =>
        {
            Some(*placement)
        }
        _ => None,
    });
    let Placement::Exact { rect, .. } = placement else {
        panic!("expected an exact placement, got {placement:?}");
    };
    assert!(
        rect.width > 0 && rect.width < 640,
        "client narrower than the frame: {rect:?}"
    );

    let id = game.window.id();
    game.close();
    sink.expect("detach", |event| {
        matches!(event, PlatformEvent::Window(WindowEvent::Detached { window }) if *window == id)
            .then_some(())
    });
    backend.stop();
    assert_eq!(backend.game_window(), None);
}

#[test]
fn discovers_a_game_that_was_running_before_tracking() {
    let _serial = serial();
    let game = FakeGame::spawn(&[]);
    let sink = Recorder::new();
    let mut backend = WindowsBackend::new(sink.clone()).unwrap();
    backend.start().unwrap();
    let (title, _) = sink.expect("attach", |event| attached(event, &game));
    assert_eq!(title, "Path of Exile");
    sink.expect("outputs", |event| match event {
        PlatformEvent::Outputs(outputs) if !outputs.is_empty() => Some(()),
        _ => None,
    });
}

#[test]
fn alt_tab_away_blurs_and_back_refocuses() {
    let _serial = serial();
    // Started first: a new window takes the foreground from the game
    let other = FakeGame::spawn(&["--class", "SiftNotTheGame", "--title", "notes"]);
    let sink = Recorder::new();
    let mut backend = WindowsBackend::new(sink.clone()).unwrap();
    backend.start().unwrap();
    let game = FakeGame::spawn(&[]);
    focus(game.window);
    sink.expect("focus", |event| focused(event, &game, true));

    sink.clear();
    focus(other.window);
    sink.expect("blur", |event| focused(event, &game, false));
    assert!(
        sink.wait(std::time::Duration::from_millis(300), &mut |event| {
            matches!(event, PlatformEvent::Window(WindowEvent::Attached { window, .. }) if *window == other.window.id())
                .then_some(())
        })
        .is_none(),
        "a window of another class must not attach"
    );

    sink.clear();
    focus(game.window);
    sink.expect("refocus", |event| focused(event, &game, true));
}
