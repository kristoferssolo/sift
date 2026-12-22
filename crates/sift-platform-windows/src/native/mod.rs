//! The Win32 side of the backend
mod clipboard;
mod desktop;
mod input;
mod keyboard;
mod overlay;
mod tracker;
mod trigger;
mod util;

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

use sift_platform_api::{
    Backend, Capabilities, ClickThrough, Clipboard, ClipboardAccess, ClipboardText, Feature,
    FocusControl, FocusTarget, GameWindowTracker, HotkeyBinding, HotkeyMode, HotkeyService,
    Injection, InputInjector, KeyPress, PlatformError, Presentation, SharedSink, Tracking,
};
use windows_sys::Win32::{
    System::Threading::GetCurrentProcessId,
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow},
    },
};

pub use crate::native::overlay::OverlayWindow;
use crate::{
    native::{
        input::{Command, InputThread},
        tracker::TrackerThread,
        util::{Win32Error, hwnd, raw},
    },
    tracker::RawWindow,
};

/// Makes the process `PerMonitorV2` DPI aware, as the application manifest
/// should; returns whether the call succeeded
///
/// Fails harmlessly when the awareness is already set, for example by
/// winit. The tracker thread sets its own awareness either way.
pub fn enable_per_monitor_dpi() -> bool {
    // SAFETY: a process-wide setting with a constant argument
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 }
}

/// What the tracker shares with the other threads
#[derive(Debug, Default)]
struct Shared {
    game_window: AtomicUsize,
    game_process: AtomicU32,
}

impl Shared {
    fn set_game(&self, game: Option<(RawWindow, u32)>) {
        let (window, process) = game.map_or((0, 0), |(window, process)| (window.0, process));
        self.game_process.store(process, Ordering::Release);
        self.game_window.store(window, Ordering::Release);
    }

    fn game_window(&self) -> Option<RawWindow> {
        let window = self.game_window.load(Ordering::Acquire);
        (window != 0).then_some(RawWindow(window))
    }

    /// Whether the tracked game window has the foreground now
    fn game_focused(&self) -> bool {
        // SAFETY: no arguments
        let foreground = raw(unsafe { GetForegroundWindow() });
        foreground.is_some() && foreground == self.game_window()
    }

    fn game_process(&self) -> Option<u32> {
        let process = self.game_process.load(Ordering::Acquire);
        (process != 0).then_some(process)
    }
}

struct Inner {
    sink: SharedSink,
    shared: Arc<Shared>,
    tracker: Mutex<Option<TrackerThread>>,
    overlay: Mutex<Option<RawWindow>>,
    // Dropped last: the tracker thread sends to it while stopping
    input: InputThread,
}

/// The Windows backend; clones share one set of threads
#[derive(Clone)]
pub struct WindowsBackend {
    inner: Arc<Inner>,
}

impl WindowsBackend {
    /// Starts the input thread; tracking starts with
    /// [`GameWindowTracker::start`]
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when the input thread or its
    /// window cannot be created.
    pub fn new(sink: SharedSink) -> Result<Self, PlatformError> {
        let shared = Arc::new(Shared::default());
        let input = InputThread::spawn(sink.clone(), shared.clone())?;
        Ok(Self {
            inner: Arc::new(Inner {
                sink,
                shared,
                tracker: Mutex::new(None),
                overlay: Mutex::new(None),
                input,
            }),
        })
    }

    /// Names the overlay window that [`FocusTarget::Overlay`] activates
    pub fn set_overlay_window(&self, window: Option<RawWindow>) {
        *self
            .inner
            .overlay
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = window;
    }

    /// The tracked game window, if any
    #[must_use]
    pub fn game_window(&self) -> Option<RawWindow> {
        self.inner.shared.game_window()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // Stop tracking before the input thread goes away
        drop(
            self.tracker
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
    }
}

impl Backend for WindowsBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            presentation: Presentation::Overlay,
            click_through: ClickThrough::Regions,
            tracking: Tracking::Exact,
            hotkeys: HotkeyMode::FocusScoped,
            clipboard: ClipboardAccess::Unfocused,
            clipboard_sequence: true,
            injection: true,
            focus_control: true,
        }
    }
}

impl GameWindowTracker for WindowsBackend {
    fn start(&mut self) -> Result<(), PlatformError> {
        let mut tracker = self
            .inner
            .tracker
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if tracker.is_none() {
            *tracker = Some(TrackerThread::spawn(
                self.inner.sink.clone(),
                self.inner.shared.clone(),
                self.inner.input.sender(),
            )?);
        }
        drop(tracker);
        Ok(())
    }

    fn stop(&mut self) {
        let stopped = self
            .inner
            .tracker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(stopped);
    }
}

impl HotkeyService for WindowsBackend {
    fn bind(&mut self, bindings: &[HotkeyBinding]) -> Result<(), PlatformError> {
        self.inner.input.sender().bind(bindings)
    }
}

impl InputInjector for WindowsBackend {
    /// Checks focus now and queues the key sequence on the input thread,
    /// which runs its timed steps without blocking the caller and stops if
    /// the game loses focus meanwhile
    fn inject(&mut self, injection: Injection, press: KeyPress) -> Result<(), PlatformError> {
        if !self.inner.shared.game_focused() {
            return Err(PlatformError::GameNotFocused);
        }
        self.inner.input.sender().send(Command::Inject {
            injection,
            sequence: press.sequence(),
        })
    }

    /// Queued behind any running injection, so it releases what that
    /// injection left down
    fn release_modifiers(&mut self) -> Result<(), PlatformError> {
        self.inner.input.sender().send(Command::ReleaseModifiers)
    }
}

impl Clipboard for WindowsBackend {
    fn read_text(&mut self) -> Result<Option<ClipboardText>, PlatformError> {
        clipboard::read_text(&self.inner.shared)
    }

    fn write_text(&mut self, text: &str) -> Result<(), PlatformError> {
        clipboard::write_text(hwnd(self.inner.input.sender().window()), text)
    }
}

impl FocusControl for WindowsBackend {
    fn focus(&mut self, target: FocusTarget) -> Result<(), PlatformError> {
        let window = match target {
            FocusTarget::Overlay => *self
                .inner
                .overlay
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            FocusTarget::Game => {
                // Only from a Sift window: never pull the game over another app
                if !own_window_in_front() {
                    return Ok(());
                }
                self.game_window()
            }
        };
        let window = window.ok_or(PlatformError::Unsupported(Feature::FocusControl))?;
        // SAFETY: a window handle; fails without the foreground right
        if unsafe { SetForegroundWindow(hwnd(window)) } == 0 {
            return Err(Win32Error::platform("SetForegroundWindow"));
        }
        Ok(())
    }
}

fn own_window_in_front() -> bool {
    // SAFETY: no arguments
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_null() {
        return false;
    }
    let mut process = 0;
    // SAFETY: `process` outlives the call
    unsafe { GetWindowThreadProcessId(foreground, &raw mut process) };
    // SAFETY: no arguments
    process == unsafe { GetCurrentProcessId() }
}
