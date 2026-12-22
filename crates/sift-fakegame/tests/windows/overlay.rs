//! Overlay styling over the fake game (PoC-W1 styles and placement, PoC-W2
//! region click-through)
//!
//! The overlay is a plain popup window created on the test thread, standing
//! in for the shell's winit window; the styling does not depend on how the
//! window renders.
use std::ptr;

use sift_platform_api::{InputMode, PhysicalRect};
use sift_platform_windows::{OverlayWindow, RawWindow, enable_per_monitor_dpi, style};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::Input::KeyboardAndMouse::VK_MENU,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW,
        GetWindowRect, MA_NOACTIVATE, RegisterClassExW, SendMessageW, SetWindowLongPtrW,
        WM_MOUSEACTIVATE, WNDCLASSEXW, WS_EX_APPWINDOW, WS_POPUP, WindowFromPoint,
    },
};

use crate::{FakeGame, focus, foreground, hwnd, serial, tap, wait_until};

const GAME_RECT: PhysicalRect = PhysicalRect {
    x: 200,
    y: 150,
    width: 900,
    height: 700,
};

/// A popup window on this thread, destroyed on drop
struct Popup(HWND);

impl Popup {
    fn new() -> Self {
        let class: Vec<u16> = "SiftOverlayTest\0".encode_utf16().collect();
        // SAFETY: null asks for this executable's module
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let description = WNDCLASSEXW {
            cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap(),
            lpfnWndProc: Some(popup_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: registering twice in one process fails harmlessly
        unsafe { RegisterClassExW(&raw const description) };
        // SAFETY: a hidden popup of the class above
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        };
        assert!(!window.is_null());
        Self(window)
    }

    fn raw(&self) -> RawWindow {
        RawWindow(self.0.expose_provenance())
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: created on this thread
        unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn popup_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: default handling
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn ex_style(window: HWND) -> u32 {
    // SAFETY: a window handle
    let value = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    u32::try_from(value.cast_unsigned() & 0xFFFF_FFFF).unwrap()
}

fn window_at(x: i32, y: i32) -> usize {
    // SAFETY: a plain point query
    unsafe { WindowFromPoint(POINT { x, y }) }.expose_provenance()
}

/// The fake game focused and an overlay covering its window rectangle
fn setup() -> (FakeGame, Popup, OverlayWindow) {
    enable_per_monitor_dpi();
    let rect = format!(
        "{},{},{},{}",
        GAME_RECT.x, GAME_RECT.y, GAME_RECT.width, GAME_RECT.height
    );
    let game = FakeGame::spawn(&["--rect", &rect]);
    focus(game.window);
    let popup = Popup::new();
    // SAFETY: the popup is live and owned by this thread
    let overlay = unsafe { OverlayWindow::attach(popup.raw()) }.unwrap();
    overlay.set_bounds(GAME_RECT).unwrap();
    (game, popup, overlay)
}

#[test]
fn styles_survive_rewrites_and_showing_never_activates() {
    let _serial = serial();
    let (game, popup, overlay) = setup();
    overlay.show().unwrap();
    assert_eq!(foreground(), game.window.0, "showing took the foreground");
    assert_eq!(ex_style(popup.0) & style::REQUIRED, style::REQUIRED);

    // What winit does on every flag change: rewrite the extended style
    // SAFETY: a window of this thread
    unsafe {
        SetWindowLongPtrW(
            popup.0,
            GWL_EXSTYLE,
            isize::try_from(WS_EX_APPWINDOW).unwrap(),
        )
    };
    let kept = ex_style(popup.0);
    assert_eq!(kept & style::REQUIRED, style::REQUIRED, "{kept:#x}");
    assert_eq!(kept & WS_EX_APPWINDOW, 0, "{kept:#x}");

    // SAFETY: a window of this thread
    let answer = unsafe {
        SendMessageW(
            popup.0,
            WM_MOUSEACTIVATE,
            hwnd(game.window).expose_provenance(),
            0,
        )
    };
    assert_eq!(answer, LRESULT::try_from(MA_NOACTIVATE).unwrap());
    overlay.set_takes_focus(true).unwrap();
    // SAFETY: a window of this thread
    let answer = unsafe {
        SendMessageW(
            popup.0,
            WM_MOUSEACTIVATE,
            hwnd(game.window).expose_provenance(),
            0,
        )
    };
    assert_ne!(answer, LRESULT::try_from(MA_NOACTIVATE).unwrap());
}

#[test]
fn an_activated_overlay_returns_focus_to_the_game_when_it_hides() {
    let _serial = serial();
    let (game, popup, overlay) = setup();
    overlay.set_takes_focus(true).unwrap();
    overlay.show().unwrap();
    // Windows lets only the process with the last input take the foreground
    tap(VK_MENU);
    overlay.activate().unwrap();
    let overlay_window = popup.0.expose_provenance();
    wait_until("the overlay has focus", || foreground() == overlay_window);
    overlay.hide().unwrap();
    wait_until("the game has focus", || foreground() == game.window.0);
}

#[test]
fn bounds_are_physical_pixels() {
    let _serial = serial();
    let (_game, popup, overlay) = setup();
    let target = PhysicalRect {
        x: 333,
        y: 222,
        width: 517,
        height: 311,
    };
    overlay.set_bounds(target).unwrap();
    let mut rect = RECT::default();
    // SAFETY: `rect` outlives the call
    unsafe { GetWindowRect(popup.0, &raw mut rect) };
    assert_eq!(
        (rect.left, rect.top, rect.right, rect.bottom),
        (333, 222, 850, 533)
    );
}

#[test]
fn regions_take_clicks_inside_and_pass_them_outside() {
    let _serial = serial();
    let (game, popup, overlay) = setup();
    overlay.show().unwrap();
    let overlay_window = popup.0.expose_provenance();
    let panel = PhysicalRect {
        x: 50,
        y: 40,
        width: 200,
        height: 120,
    };
    // Screen points over the game: one inside the panel, one outside it
    let inside = (300, 250);
    let outside = (800, 650);

    overlay.set_input(InputMode::Regions, &[panel]).unwrap();
    assert_eq!(
        window_at(inside.0, inside.1),
        overlay_window,
        "inside the panel"
    );
    assert_eq!(
        window_at(outside.0, outside.1),
        game.window.0,
        "outside the panel"
    );

    overlay.set_input(InputMode::Regions, &[]).unwrap();
    assert_eq!(
        window_at(inside.0, inside.1),
        game.window.0,
        "an empty region"
    );

    overlay.set_input(InputMode::Interactive, &[]).unwrap();
    assert_eq!(
        window_at(outside.0, outside.1),
        overlay_window,
        "interactive"
    );

    overlay.set_input(InputMode::Passive, &[]).unwrap();
    assert_eq!(window_at(inside.0, inside.1), game.window.0, "passive");
    assert_eq!(ex_style(popup.0) & style::PASS_THROUGH, style::PASS_THROUGH);

    overlay.set_input(InputMode::Interactive, &[]).unwrap();
    overlay.hide().unwrap();
    assert_eq!(window_at(inside.0, inside.1), game.window.0, "hidden");
    overlay.show().unwrap();
    assert_eq!(window_at(inside.0, inside.1), overlay_window, "shown again");
    assert_eq!(foreground(), game.window.0, "the game kept the foreground");
}
