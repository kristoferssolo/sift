//! Overlay styling for a window the shell created
//!
//! Independent of how the window renders. A subclass keeps the extended
//! styles winit would overwrite ([`style::enforce`]), answers
//! `WM_MOUSEACTIVATE` with `MA_NOACTIVATE` unless the surface may take
//! keyboard focus, and keeps the physical size across DPI changes so the
//! shell's placement wins. Showing uses `SW_SHOWNA`; hiding cloaks the
//! window and makes it click-through while it stays mapped, so its GPU
//! resources survive (ADR 0013). Placement is in physical pixels. Click
//! regions use `SetWindowRgn`, which also clips painting outside them.
//!
//! A cloaked window would keep keyboard focus, so a surface that took it
//! gives it back to the window it came from when it hides.
use std::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use sift_platform_api::{InputMode, PhysicalRect, PlatformError};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute},
            Gdi::{CombineRgn, CreateRectRgn, DeleteObject, HRGN, RGN_OR, SetWindowRgn},
        },
        System::Threading::GetCurrentThreadId,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
                GetWindowThreadProcessId, HWND_TOPMOST, IsWindow, LWA_ALPHA, MA_NOACTIVATE,
                STYLESTRUCT, SW_SHOWNA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
                SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow,
                WM_GETDPISCALEDSIZE, WM_MOUSEACTIVATE, WM_NCDESTROY, WM_STYLECHANGING,
            },
        },
    },
    core::BOOL,
};

use crate::{
    native::{
        own_window_in_front,
        util::{Failure, Win32Error, hwnd},
    },
    style,
    tracker::RawWindow,
};

/// Identifies Sift's subclass among others on the same window
const SUBCLASS_ID: usize = 0x5346_5457;

/// The other application's window that last had focus when a surface took
/// it; shared by all surfaces, since focus can pass between them first
static FOCUS_CAME_FROM: AtomicUsize = AtomicUsize::new(0);

/// Notes who has the foreground, unless it is a Sift window
fn note_foreground() {
    if !own_window_in_front() {
        // SAFETY: no arguments
        let window = unsafe { GetForegroundWindow() };
        FOCUS_CAME_FROM.store(window.expose_provenance(), Ordering::Relaxed);
    }
}

/// What the subclass reads on every message
#[derive(Debug, Default)]
struct State {
    pass_through: AtomicBool,
    hidden: AtomicBool,
    takes_focus: AtomicBool,
}

impl State {
    fn passes_through(&self) -> bool {
        self.pass_through.load(Ordering::Relaxed) || self.hidden.load(Ordering::Relaxed)
    }
}

/// A shell window styled as an overlay; the styling is removed on drop
#[derive(Debug)]
pub struct OverlayWindow {
    window: RawWindow,
    state: *mut State,
}

// SAFETY: the handle is an integer and the state is atomics. `Drop` removes
// the subclass only on the window's own thread and leaks the state anywhere
// else, so moving the value between threads cannot free state the subclass
// still reads.
unsafe impl Send for OverlayWindow {}

// SAFETY: every method takes `&self` and touches only atomics and Win32
// calls that accept any thread
unsafe impl Sync for OverlayWindow {}

impl OverlayWindow {
    /// Subclasses `window`, applies the overlay styles and disables DWM
    /// show and hide transitions
    ///
    /// # Safety
    ///
    /// `window` must be a live top-level window created by the calling
    /// thread, which must keep pumping its messages.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when the subclass cannot be set.
    pub unsafe fn attach(window: RawWindow) -> Result<Self, PlatformError> {
        let state = Box::into_raw(Box::<State>::default());
        let handle = hwnd(window);
        // SAFETY: the caller guarantees a live window on this thread; the
        // state outlives the subclass, which `Drop` removes
        let ok = unsafe {
            SetWindowSubclass(
                handle,
                Some(subclass_proc),
                SUBCLASS_ID,
                state.expose_provenance(),
            )
        };
        if ok == 0 {
            // SAFETY: allocated above and never shared
            drop(unsafe { Box::from_raw(state) });
            return Err(Failure::platform("SetWindowSubclass failed"));
        }
        let overlay = Self { window, state };
        overlay.dwm_flag(DWMWA_TRANSITIONS_FORCEDISABLED, true)?;
        overlay.restyle()?;
        Ok(overlay)
    }

    /// The styled window
    #[must_use]
    pub const fn window(&self) -> RawWindow {
        self.window
    }

    fn state(&self) -> &State {
        // SAFETY: allocated in `attach` and freed only in `Drop`
        unsafe { &*self.state }
    }

    /// Uncloaks the window, shows it without activating it and raises it
    /// to the top of the topmost band
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when DWM or the window manager
    /// refuses.
    pub fn show(&self) -> Result<(), PlatformError> {
        self.state().hidden.store(false, Ordering::Relaxed);
        self.restyle()?;
        self.dwm_flag(DWMWA_CLOAK, false)?;
        // SAFETY: a window handle; the return value is the previous state
        unsafe { ShowWindow(hwnd(self.window), SW_SHOWNA) };
        self.raise()
    }

    /// Gives the window keyboard focus without waiting for a click
    ///
    /// Windows allows this only shortly after input to Sift, such as a
    /// hotkey press.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when Windows refuses.
    pub fn activate(&self) -> Result<(), PlatformError> {
        note_foreground();
        set_foreground(hwnd(self.window))
    }

    /// Returns keyboard focus to the window it came from, if this window
    /// has it
    fn give_back_focus(&self) -> Result<(), PlatformError> {
        let previous = hwnd(RawWindow(FOCUS_CAME_FROM.load(Ordering::Relaxed)));
        // SAFETY: queries that accept any handle
        let (focused, alive) = unsafe {
            (
                GetForegroundWindow() == hwnd(self.window),
                IsWindow(previous) != 0,
            )
        };
        if focused && alive {
            set_foreground(previous)
        } else {
            Ok(())
        }
    }

    /// Cloaks the window and lets every click through; it stays mapped, and
    /// keyboard focus returns to where it came from
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when DWM or the window manager
    /// refuses.
    pub fn hide(&self) -> Result<(), PlatformError> {
        self.state().hidden.store(true, Ordering::Relaxed);
        self.dwm_flag(DWMWA_CLOAK, true)?;
        self.restyle()?;
        self.give_back_focus()
    }

    /// Moves the window to the top of the topmost band without activating
    /// it; other topmost windows can cover it, so the shell reasserts this
    /// when the game regains focus
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when the window manager refuses.
    pub fn raise(&self) -> Result<(), PlatformError> {
        self.position(None, SWP_NOMOVE | SWP_NOSIZE)
    }

    /// Places the window at `rect` in physical virtual-screen pixels
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when the window manager refuses.
    pub fn set_bounds(&self, rect: PhysicalRect) -> Result<(), PlatformError> {
        self.position(Some(rect), 0)
    }

    /// Sets how the window takes clicks
    ///
    /// `region` holds window-relative physical rectangles and applies in
    /// [`InputMode::Regions`] only; an empty region passes every click.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when a region cannot be built or
    /// applied.
    pub fn set_input(&self, mode: InputMode, region: &[PhysicalRect]) -> Result<(), PlatformError> {
        let passive = mode == InputMode::Passive;
        self.state().pass_through.store(passive, Ordering::Relaxed);
        self.restyle()?;
        let shape = match mode {
            InputMode::Regions => build_region(region)?,
            InputMode::Passive | InputMode::Interactive => ptr::null_mut(),
        };
        // SAFETY: on success the system owns `shape`; null removes the region
        if unsafe { SetWindowRgn(hwnd(self.window), shape, 1) } == 0 {
            if !shape.is_null() {
                // SAFETY: the system refused it, so it is still ours
                unsafe { DeleteObject(shape) };
            }
            return Err(Win32Error::platform("SetWindowRgn"));
        }
        Ok(())
    }

    /// Sets whether the window may have keyboard focus; when it may not, a
    /// click no longer activates it and focus it has goes back
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when Windows refuses to move the
    /// focus.
    pub fn set_takes_focus(&self, takes_focus: bool) -> Result<(), PlatformError> {
        self.state()
            .takes_focus
            .store(takes_focus, Ordering::Relaxed);
        if takes_focus {
            Ok(())
        } else {
            self.give_back_focus()
        }
    }

    /// Rewrites the extended style so the subclass applies the current
    /// state, then refreshes the frame
    fn restyle(&self) -> Result<(), PlatformError> {
        let handle = hwnd(self.window);
        // SAFETY: a window handle
        let current = unsafe { GetWindowLongPtrW(handle, GWL_EXSTYLE) };
        let proposed = u32::try_from(current.cast_unsigned() & 0xFFFF_FFFF).unwrap_or(0);
        let passes = self.state().passes_through();
        let wanted = isize::try_from(style::enforce(proposed, passes)).unwrap_or(current);
        // SAFETY: a window handle; WM_STYLECHANGING passes through the subclass
        unsafe { SetWindowLongPtrW(handle, GWL_EXSTYLE, wanted) };
        if passes {
            // SAFETY: a layered window; a fully opaque alpha keeps it visible
            unsafe { SetLayeredWindowAttributes(handle, 0, u8::MAX, LWA_ALPHA) };
        }
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
        self.position(None, flags)
    }

    fn position(&self, rect: Option<PhysicalRect>, flags: u32) -> Result<(), PlatformError> {
        let (x, y, width, height) = rect
            .map_or(Some((0, 0, 0, 0)), |rect| {
                Some((
                    rect.x,
                    rect.y,
                    i32::try_from(rect.width).ok()?,
                    i32::try_from(rect.height).ok()?,
                ))
            })
            .ok_or_else(|| Failure::platform("overlay bounds do not fit Win32 coordinates"))?;
        let flags = flags | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // SAFETY: a window handle and plain integers
        let ok =
            unsafe { SetWindowPos(hwnd(self.window), HWND_TOPMOST, x, y, width, height, flags) };
        if ok == 0 {
            return Err(Win32Error::platform("SetWindowPos"));
        }
        Ok(())
    }

    fn dwm_flag(&self, attribute: i32, value: bool) -> Result<(), PlatformError> {
        let value: BOOL = value.into();
        let attribute = u32::try_from(attribute).unwrap_or(0);
        // SAFETY: `value` is a BOOL that outlives the call
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd(self.window),
                attribute,
                (&raw const value).cast::<c_void>(),
                crate::native::util::size_of_u32::<BOOL>(),
            )
        };
        if result < 0 {
            return Err(Failure::platform("DwmSetWindowAttribute failed"));
        }
        Ok(())
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        let handle = hwnd(self.window);
        // SAFETY: a window handle; zero for a destroyed window
        let owner = unsafe { GetWindowThreadProcessId(handle, ptr::null_mut()) };
        // SAFETY: no arguments
        let here = unsafe { GetCurrentThreadId() };
        if owner == here {
            // SAFETY: removes the subclass this value installed, on its thread
            unsafe { RemoveWindowSubclass(handle, Some(subclass_proc), SUBCLASS_ID) };
        }
        if owner == here || owner == 0 {
            // SAFETY: the subclass is gone (or the window is), so nothing
            // reads the state any more
            drop(unsafe { Box::from_raw(self.state) });
        }
        // Otherwise the subclass may still run: leak the state rather than
        // free it under the window's thread
    }
}

fn set_foreground(window: HWND) -> Result<(), PlatformError> {
    // SAFETY: a window handle; fails without the foreground right
    if unsafe { SetForegroundWindow(window) } == 0 {
        return Err(Win32Error::platform("SetForegroundWindow"));
    }
    Ok(())
}

/// The union of `rects` as a region, empty when there are none
fn build_region(rects: &[PhysicalRect]) -> Result<HRGN, PlatformError> {
    let rectangle = |rect: &PhysicalRect| -> Option<HRGN> {
        let right = rect.x.checked_add(i32::try_from(rect.width).ok()?)?;
        let bottom = rect.y.checked_add(i32::try_from(rect.height).ok()?)?;
        // SAFETY: plain coordinates; null on failure
        let region = unsafe { CreateRectRgn(rect.x, rect.y, right, bottom) };
        (!region.is_null()).then_some(region)
    };
    let empty = PhysicalRect {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };
    let region = rectangle(&empty).ok_or_else(|| Win32Error::platform("CreateRectRgn"))?;
    for rect in rects {
        let Some(part) = rectangle(rect) else {
            // SAFETY: created above and not handed out
            unsafe { DeleteObject(region) };
            return Err(Win32Error::platform("CreateRectRgn"));
        };
        // SAFETY: both regions are live; the result goes into `region`
        unsafe {
            CombineRgn(region, region, part, RGN_OR);
            DeleteObject(part);
        }
    }
    Ok(region)
}

unsafe extern "system" fn subclass_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the state installed with this subclass, alive until
    // the subclass is removed
    let state = unsafe { ptr::with_exposed_provenance::<State>(data).as_ref() };
    match (message, state) {
        (WM_STYLECHANGING, Some(state)) if is_ex_style(wparam) => {
            let change = ptr::with_exposed_provenance_mut::<STYLESTRUCT>(lparam.cast_unsigned());
            // SAFETY: WM_STYLECHANGING passes a writable STYLESTRUCT
            if let Some(change) = unsafe { change.as_mut() } {
                change.styleNew = style::enforce(change.styleNew, state.passes_through());
            }
            0
        }
        (WM_MOUSEACTIVATE, Some(state)) if !state.takes_focus.load(Ordering::Relaxed) => {
            LRESULT::try_from(MA_NOACTIVATE).unwrap_or(0)
        }
        (WM_MOUSEACTIVATE, Some(_)) => {
            note_foreground();
            // SAFETY: default handling for this window's message
            unsafe { DefSubclassProc(window, message, wparam, lparam) }
        }
        (WM_GETDPISCALEDSIZE, _) => {
            // Keep the physical size; the shell re-applies its placement
            let mut rect = RECT::default();
            let size = ptr::with_exposed_provenance_mut::<SIZE>(lparam.cast_unsigned());
            // SAFETY: `rect` outlives the call; WM_GETDPISCALEDSIZE passes a
            // writable SIZE
            unsafe {
                if GetWindowRect(window, &raw mut rect) != 0
                    && let Some(size) = size.as_mut()
                {
                    size.cx = rect.right.saturating_sub(rect.left);
                    size.cy = rect.bottom.saturating_sub(rect.top);
                    return 1;
                }
            }
            // SAFETY: default handling for this window's message
            unsafe { DefSubclassProc(window, message, wparam, lparam) }
        }
        (WM_NCDESTROY, _) => {
            // SAFETY: removes this subclass from the window being destroyed
            unsafe { RemoveWindowSubclass(window, Some(subclass_proc), SUBCLASS_ID) };
            // SAFETY: default handling for this window's message
            unsafe { DefSubclassProc(window, message, wparam, lparam) }
        }
        // SAFETY: default handling for this window's message
        _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
    }
}

fn is_ex_style(wparam: WPARAM) -> bool {
    isize::try_from(GWL_EXSTYLE).is_ok_and(|index| wparam.cast_signed() == index)
}
