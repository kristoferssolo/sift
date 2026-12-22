//! Overlay surfaces on Windows: iced windows styled by `OverlayWindow`
//!
//! Each surface is an undecorated, initially hidden iced window that a
//! `window::run` task subclasses on the event-loop thread. The host then
//! drives it natively: physical bounds from the game frame, `SW_SHOWNA`
//! show and cloak hide, keyboard focus only for surfaces that ask for it, and `SetWindowRgn` click regions.
//!
//! Which iced runner hosts these windows is gate D1 (roadmap P6), and the
//! surfaces render opaque until `DirectComposition` lands (P7).
use iced::{
    Size, Task,
    window::{self, Level, Window, raw_window_handle::RawWindowHandle, settings::PlatformSpecific},
};
use sift_platform::{OverlayWindow, RawWindow};
use sift_platform_api::{InputMode, PhysicalRect, PlatformError};

use crate::overlay::host::{Attached, StyledWindow};

impl StyledWindow for OverlayWindow {
    fn show(&self) -> Result<(), PlatformError> {
        Self::show(self)
    }

    fn hide(&self) -> Result<(), PlatformError> {
        Self::hide(self)
    }

    fn set_bounds(&self, rect: PhysicalRect) -> Result<(), PlatformError> {
        Self::set_bounds(self, rect)
    }

    fn set_input(&self, mode: InputMode, region: &[PhysicalRect]) -> Result<(), PlatformError> {
        Self::set_input(self, mode, region)
    }

    fn set_takes_focus(&self, takes_focus: bool) -> Result<(), PlatformError> {
        Self::set_takes_focus(self, takes_focus)
    }

    fn activate(&self) -> Result<(), PlatformError> {
        Self::activate(self)
    }
}

/// Opens a hidden overlay window and styles it, for
/// [`OverlayHost::new`](crate::overlay::host::OverlayHost::new)
pub fn open_overlay() -> (window::Id, Task<Attached<OverlayWindow>>) {
    let (window, open) = window::open(settings());
    let styled = window::run(window, style).map(move |result| Attached::new(window, result));
    (window, open.discard().chain(styled))
}

fn settings() -> window::Settings {
    window::Settings {
        size: Size::new(1.0, 1.0),
        visible: false,
        resizable: false,
        decorations: false,
        transparent: true,
        level: Level::AlwaysOnTop,
        exit_on_close_request: false,
        platform_specific: PlatformSpecific {
            drag_and_drop: false,
            skip_taskbar: true,
            undecorated_shadow: false,
            ..PlatformSpecific::default()
        },
        ..window::Settings::default()
    }
}

/// Subclasses the window; runs on the event-loop thread that created it
fn style(window: &dyn Window) -> Result<OverlayWindow, String> {
    let handle = window.window_handle().map_err(|error| error.to_string())?;
    let raw = match handle.as_raw() {
        RawWindowHandle::Win32(handle) => RawWindow(handle.hwnd.get().cast_unsigned()),
        other => return Err(format!("expected a Win32 window, got {other:?}")),
    };
    // SAFETY: iced runs `window::run` on the event-loop thread, which
    // created the window and keeps pumping its messages
    unsafe { OverlayWindow::attach(raw) }.map_err(|error| error.to_string())
}
