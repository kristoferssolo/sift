//! The keyboard behind the executor: `SendInput` and the async key state
use std::{thread, time::Duration};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW,
    SendInput, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
    VK_RWIN,
};

use crate::{
    execute::Keyboard,
    keys::ScanCode,
    native::{Shared, util::size_of_i32},
    plan::PlanKey,
};

/// Tags Sift's injected input in `dwExtraInfo`
pub(super) const INJECTED_TAG: usize = 0x5349_4654;

pub(super) struct SystemKeyboard<'a> {
    pub(super) shared: &'a Shared,
}

impl Keyboard for SystemKeyboard<'_> {
    /// UIPI blocks are silent: they count as accepted and show only as the
    /// clipboard not changing
    fn send(&mut self, key: PlanKey, down: bool) -> bool {
        let up = if down { 0 } else { KEYEVENTF_KEYUP };
        let (virtual_key, scan, flags) = match key {
            PlanKey::Scan(scan) => scan_input(scan),
            PlanKey::Virtual(virtual_key) => {
                // SAFETY: a pure table lookup in the active layout
                let mapped = unsafe { MapVirtualKeyW(u32::from(virtual_key), MAPVK_VK_TO_VSC_EX) };
                ScanCode::from_mapped(mapped).map_or((virtual_key, 0, 0), scan_input)
            }
            PlanKey::Unicode(unit) => (0, unit, KEYEVENTF_UNICODE),
        };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: virtual_key,
                    wScan: scan,
                    dwFlags: flags | up,
                    time: 0,
                    dwExtraInfo: INJECTED_TAG,
                },
            },
        };
        // SAFETY: one initialised INPUT of the declared size
        unsafe { SendInput(1, &raw const input, size_of_i32::<INPUT>()) == 1 }
    }

    fn pause(&mut self, duration: Duration) {
        thread::sleep(duration);
    }

    fn game_focused(&mut self) -> bool {
        self.shared.game_focused()
    }
}

const fn scan_input(scan: ScanCode) -> (u16, u16, u32) {
    let extended = if scan.extended {
        KEYEVENTF_EXTENDEDKEY
    } else {
        0
    };
    (0, scan.code, KEYEVENTF_SCANCODE | extended)
}

/// The modifier keys held now, physical or injected
pub(super) fn held() -> Vec<ScanCode> {
    [
        (VK_LCONTROL, ScanCode::CONTROL),
        (VK_RCONTROL, ScanCode::RIGHT_CONTROL),
        (VK_LMENU, ScanCode::ALT),
        (VK_RMENU, ScanCode::RIGHT_ALT),
        (VK_LSHIFT, ScanCode::SHIFT),
        (VK_RSHIFT, ScanCode::RIGHT_SHIFT),
        (VK_LWIN, ScanCode::WIN),
        (VK_RWIN, ScanCode::RIGHT_WIN),
    ]
    .into_iter()
    // SAFETY: reads the async key state; no pointers
    .filter(|(key, _)| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
    .map(|(_, scan)| scan)
    .collect()
}
