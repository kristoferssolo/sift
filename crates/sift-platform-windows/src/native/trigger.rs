//! Tells a hotkey that is still held from one pressed again
//!
//! An injection releases the hotkey's own key while the user may still hold
//! it. Windows then takes the next auto-repeat for a new press, which
//! `MOD_NOREPEAT` no longer filters, and one long press would copy over and
//! over. Only raw input reports the user's own key-up, so it is registered
//! from the injection until that key-up arrives and costs nothing otherwise.
use std::{mem::MaybeUninit, ptr};

use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::{
            GetRawInputData, HRAWINPUT, KeyboardAndMouse::GetAsyncKeyState, RAWINPUT,
            RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
            RIM_TYPEKEYBOARD, RegisterRawInputDevices,
        },
        WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, RI_KEY_BREAK, WM_INPUT},
    },
};

use crate::native::{keyboard::INJECTED_TAG, util::size_of_u32};

/// The key of the last hotkey, while the user may still hold it
pub(super) struct HeldTrigger {
    window: HWND,
    key: Option<u16>,
}

impl HeldTrigger {
    pub(super) const fn new(window: HWND) -> Self {
        Self { window, key: None }
    }

    /// Starts watching `key` if it is down; call before releasing it
    pub(super) fn watch(&mut self, key: u16) {
        // Registered before the check, so a key-up in between is not missed
        if !register(RIDEV_INPUTSINK, self.window) {
            return;
        }
        // SAFETY: reads the async key state; no pointers
        if unsafe { GetAsyncKeyState(i32::from(key)) } < 0 {
            self.key = Some(key);
        } else {
            self.forget();
        }
    }

    /// Handles a `WM_INPUT` message: the user's key-up ends the watch
    pub(super) fn raw_input(&mut self, input: HRAWINPUT) {
        if self.key.is_some() && released_key(input) == self.key {
            self.forget();
        }
    }

    /// Whether a press of `key` at message time `time` is the held key
    /// repeating rather than a new press
    pub(super) fn is_repeat(&mut self, key: u16, time: u32) -> bool {
        if self.key != Some(key) {
            return false;
        }
        // Hotkey messages overtake raw input in the queue, so look for a
        // key-up that came first
        let mut message = MSG::default();
        // SAFETY: `message` outlives the call; the window is this thread's
        while unsafe { PeekMessageW(&raw mut message, self.window, WM_INPUT, WM_INPUT, PM_REMOVE) }
            != 0
        {
            self.raw_input(ptr::with_exposed_provenance_mut(
                message.lParam.cast_unsigned(),
            ));
            if self.key.is_none() {
                // Message times wrap around
                return time.wrapping_sub(message.time) > u32::MAX >> 1;
            }
        }
        true
    }

    fn forget(&mut self) {
        self.key = None;
        // Removal takes no target window
        register(RIDEV_REMOVE, ptr::null_mut());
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
