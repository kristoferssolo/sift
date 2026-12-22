//! Hotkeys, injection and the clipboard against the fake game (PoC-W4 on
//! the runner)
use std::{
    thread,
    time::{Duration, Instant},
};

use sift_platform_api::{
    Chord, Clipboard, ClipboardOwner, GameWindowTracker, HotkeyBinding, HotkeyId, HotkeyService,
    Injection, InputInjector, Key, KeyPress, Modifiers, PlatformError, PlatformEvent, WindowEvent,
};
use sift_platform_windows::WindowsBackend;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_F11, VK_MENU, VK_SHIFT,
};

use crate::{FakeGame, Recorder, TIMEOUT, focus, send, serial};

/// Starts tracking and waits until the fake game is attached and focused
fn focused_game(args: &[&str]) -> (WindowsBackend, std::sync::Arc<Recorder>, FakeGame) {
    let sink = Recorder::new();
    let mut backend = WindowsBackend::new(sink.clone()).unwrap();
    backend.start().unwrap();
    let game = FakeGame::spawn(args);
    focus(game.window);
    let id = game.window.id();
    sink.expect("game focus", |event| {
        matches!(event, PlatformEvent::Window(WindowEvent::Focus { window, focused: true }) if *window == id)
            .then_some(())
    });
    (backend, sink, game)
}

fn key_down(key: u16) -> bool {
    // SAFETY: reads the async key state
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

const fn game_copy(event: &PlatformEvent) -> Option<u64> {
    match event {
        PlatformEvent::ClipboardChanged {
            sequence: Some(sequence),
            owner: ClipboardOwner::Game,
        } => Some(sequence.0),
        _ => None,
    }
}

#[test]
fn copy_injections_reach_the_game_and_leave_no_modifier_down() {
    let _serial = serial();
    let (mut backend, sink, game) = focused_game(&["--latency", "40"]);
    let before = backend
        .read_text()
        .ok()
        .flatten()
        .and_then(|text| text.sequence);

    sink.clear();
    backend
        .inject(Injection::CopyItem, KeyPress::new(1))
        .unwrap();
    backend.release_modifiers().unwrap();
    assert_eq!(game.line(), "copy basic");
    let sequence = sink.expect("the game's copy", game_copy);
    let text = backend.read_text().unwrap().expect("item text");
    assert_eq!(text.owner, ClipboardOwner::Game);
    assert!(text.text.starts_with("Item Class: Rings"));
    assert!(!text.text.contains('{'));
    assert!(
        text.sequence
            .is_some_and(|read| Some(read) > before && read.0 >= sequence)
    );

    sink.clear();
    backend
        .inject(Injection::CopyItemAdvanced, KeyPress::new(2))
        .unwrap();
    assert_eq!(game.line(), "copy advanced");
    sink.expect("the game's advanced copy", game_copy);
    let text = backend.read_text().unwrap().expect("item text");
    assert!(text.text.contains("{ Prefix Modifier"));

    // Answered only after the queued injection has finished
    backend.bind(&[]).unwrap();
    for modifier in [VK_CONTROL, VK_MENU, VK_SHIFT] {
        assert!(!key_down(modifier), "modifier {modifier:#x} left down");
    }
}

#[test]
fn sift_writes_are_reported_as_sift() {
    let _serial = serial();
    let sink = Recorder::new();
    let mut backend = WindowsBackend::new(sink.clone()).unwrap();
    backend.write_text("sift scratch").unwrap();
    sink.expect("Sift's own write", |event| {
        matches!(
            event,
            PlatformEvent::ClipboardChanged {
                sequence: Some(_),
                owner: ClipboardOwner::Sift
            }
        )
        .then_some(())
    });
    let text = backend.read_text().unwrap().expect("text");
    assert_eq!(text.text, "sift scratch");
    assert_eq!(text.owner, ClipboardOwner::Sift);
}

#[test]
fn injection_is_refused_without_a_focused_game() {
    let _serial = serial();
    let mut backend = WindowsBackend::new(Recorder::new()).unwrap();
    assert!(matches!(
        backend.inject(Injection::CopyItem, KeyPress::new(1)),
        Err(PlatformError::GameNotFocused)
    ));
    backend.release_modifiers().unwrap();
}

fn price_check() -> HotkeyBinding {
    HotkeyBinding {
        id: HotkeyId(7),
        chord: Chord {
            modifiers: Modifiers::CTRL | Modifiers::SHIFT,
            key: Key::Function(11),
        },
    }
}

/// Takes the test chord for this thread; returns whether it was free
fn take_chord() -> bool {
    let flags = sift_platform_windows::keys::hotkey_modifiers(price_check().chord.modifiers);
    // SAFETY: a thread hotkey without a window; callers remove it
    unsafe { RegisterHotKey(std::ptr::null_mut(), 1, flags, u32::from(VK_F11)) != 0 }
}

fn release_chord() {
    // SAFETY: removes the thread hotkey `take_chord` registered
    unsafe { UnregisterHotKey(std::ptr::null_mut(), 1) };
}

/// Waits until Sift has let go of the test chord
fn wait_until_chord_is_free() {
    let deadline = Instant::now().checked_add(TIMEOUT).unwrap();
    while !take_chord() {
        assert!(Instant::now() < deadline, "Sift still holds the chord");
        thread::sleep(Duration::from_millis(10));
    }
    release_chord();
}

fn press_chord() {
    send(&[
        (VK_CONTROL, true),
        (VK_SHIFT, true),
        (VK_F11, true),
        (VK_F11, false),
        (VK_SHIFT, false),
        (VK_CONTROL, false),
    ]);
}

fn hotkey(event: &PlatformEvent) -> Option<u64> {
    match event {
        PlatformEvent::Hotkey(press) if press.hotkey == price_check().id => {
            Some(press.press.sequence())
        }
        _ => None,
    }
}

#[test]
fn hotkeys_fire_only_while_the_game_is_focused() {
    let _serial = serial();
    // Started first: a new window takes the foreground from the game
    let other = FakeGame::spawn(&["--class", "SiftNotTheGame", "--title", "notes"]);
    let (mut backend, sink, game) = focused_game(&[]);
    // The focus event follows the scope change, so the chord is registered
    // once `bind` returns
    backend.bind(&[price_check()]).unwrap();

    press_chord();
    assert_eq!(sink.expect("hotkey press", hotkey), 1);

    sink.clear();
    focus(other.window);
    let id = game.window.id();
    sink.expect("blur", |event| {
        matches!(event, PlatformEvent::Window(WindowEvent::Focus { window, focused: false }) if *window == id)
            .then_some(())
    });
    wait_until_chord_is_free();
    press_chord();
    assert!(
        sink.wait(Duration::from_millis(500), &mut hotkey).is_none(),
        "a hotkey fired while another application had focus"
    );
}

#[test]
fn a_chord_another_application_owns_is_a_conflict() {
    let _serial = serial();
    assert!(take_chord(), "the test chord must be free on the runner");
    let mut backend = WindowsBackend::new(Recorder::new()).unwrap();
    let result = backend.bind(&[price_check()]);
    release_chord();
    assert!(
        matches!(result, Err(PlatformError::HotkeyConflict(HotkeyId(7)))),
        "{result:?}"
    );
}
