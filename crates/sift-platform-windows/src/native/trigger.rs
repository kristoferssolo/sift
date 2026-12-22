//! Watches for the user's own key-up of a hotkey an injection released
//!
//! Only raw input reports it once Sift has released the key itself (see
//! [`held`](crate::held)). Raw keyboard input is registered while a key is
//! held after an injection and costs nothing otherwise.
use std::{mem::MaybeUninit, ptr};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::{
        Input::{
            GetRawInputData, HRAWINPUT, KeyboardAndMouse::GetAsyncKeyState, RAWINPUT,
            RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
            RIM_TYPEKEYBOARD, RegisterRawInputDevices,
        },
        WindowsAndMessaging::{
            DefWindowProcW, MSG, PM_REMOVE, PeekMessageW, RI_KEY_BREAK, WM_INPUT,
        },
    },
};

use crate::{
    held::HeldKeys,
    native::{keyboard::INJECTED_TAG, util::size_of_u32},
};

/// The keys of past hotkeys that the user may still hold
pub(super) struct Triggers {
    window: HWND,
    keys: HeldKeys,
}

impl Triggers {
    pub(super) fn new(window: HWND) -> Self {
        Self {
            window,
            keys: HeldKeys::default(),
        }
    }

    /// Starts watching `key` if it is down; call before releasing it
    pub(super) fn watch(&mut self, key: u16) {
        // Registered before the check, so a key-up in between is not missed
        if !register(RIDEV_INPUTSINK, self.window) {
            return;
        }
        self.drain();
        // SAFETY: reads the async key state; no pointers
        if unsafe { GetAsyncKeyState(i32::from(key)) } < 0 {
            self.keys.hold(key);
        }
        self.stop_when_idle();
    }

    /// Handles a `WM_INPUT` message sent at `time`; the caller leaves the
    /// message to default handling, which frees its data
    pub(super) fn raw_input(&mut self, input: LPARAM, time: u32) {
        self.note_release(input, time);
        self.stop_when_idle();
    }

    fn note_release(&mut self, input: LPARAM, time: u32) {
        if let Some(key) = released_key(ptr::with_exposed_provenance_mut(input.cast_unsigned())) {
            self.keys.release(key, time);
        }
    }

    /// Whether a press of `key` at message time `time` is the held key
    /// repeating rather than a new press
    pub(super) fn is_repeat(&mut self, key: u16, time: u32) -> bool {
        // Hotkey messages overtake raw input in the queue
        if self.keys.any_held() {
            self.drain();
            self.stop_when_idle();
        }
        self.keys.is_repeat(key, time)
    }

    /// Handles every raw input message already queued; the caller decides
    /// afterwards whether raw input is still needed
    fn drain(&mut self) {
        let mut message = MSG::default();
        // SAFETY: `message` outlives the call; the window is this thread's
        while unsafe { PeekMessageW(&raw mut message, self.window, WM_INPUT, WM_INPUT, PM_REMOVE) }
            != 0
        {
            self.note_release(message.lParam, message.time);
            // SAFETY: a message just retrieved for this window; frees its data
            unsafe { DefWindowProcW(self.window, WM_INPUT, message.wParam, message.lParam) };
        }
    }

    fn stop_when_idle(&self) {
        if !self.keys.any_held() {
            // Removal takes no target window
            register(RIDEV_REMOVE, ptr::null_mut());
        }
    }
}

/// Registers or removes raw keyboard input for this process
fn register(flags: u32, target: HWND) -> bool {
    let keyboard = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: flags,
        hwndTarget: target,
    };
    // SAFETY: one initialised device of the declared size
    unsafe { RegisterRawInputDevices(&raw const keyboard, 1, size_of_u32::<RAWINPUTDEVICE>()) != 0 }
}

/// The key a raw input message releases, unless Sift injected it
fn released_key(input: HRAWINPUT) -> Option<u16> {
    let mut data = MaybeUninit::<RAWINPUT>::zeroed();
    let mut size = size_of_u32::<RAWINPUT>();
    // SAFETY: `data` has room for `size` bytes; a stale handle fails
    let read = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            data.as_mut_ptr().cast(),
            &raw mut size,
            size_of_u32::<RAWINPUTHEADER>(),
        )
    };
    if read == 0 || read == u32::MAX {
        return None;
    }
    // SAFETY: zeroed is a valid value and the call above filled it
    let data = unsafe { data.assume_init() };
    if data.header.dwType != RIM_TYPEKEYBOARD {
        return None;
    }
    // SAFETY: the header says this is keyboard data
    let keyboard = unsafe { data.data.keyboard };
    let released = u32::from(keyboard.Flags) & RI_KEY_BREAK != 0;
    let injected = usize::try_from(keyboard.ExtraInformation) == Ok(INJECTED_TAG);
    (released && !injected).then_some(keyboard.VKey)
}
