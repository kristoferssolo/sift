//! Key and modifier codes shared by hotkeys and injection
//!
//! Plain constants instead of `windows-sys` items, so the tables and the
//! injection planner compile and test on every OS.
use sift_platform_api::{Key, Modifiers};

/// `RegisterHotKey` modifier flags
pub mod hotkey_flags {
    pub const ALT: u32 = 0x0001;
    pub const CONTROL: u32 = 0x0002;
    pub const SHIFT: u32 = 0x0004;
    pub const WIN: u32 = 0x0008;
    /// Holding the chord down does not repeat the press
    pub const NO_REPEAT: u32 = 0x4000;
}

/// A set-1 keyboard scan code
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScanCode {
    pub code: u16,
    /// Sent with the extended-key prefix
    pub extended: bool,
}

impl ScanCode {
    pub const CONTROL: Self = Self::plain(0x1D);
    pub const RIGHT_CONTROL: Self = Self::extended(0x1D);
    pub const SHIFT: Self = Self::plain(0x2A);
    pub const RIGHT_SHIFT: Self = Self::plain(0x36);
    pub const ALT: Self = Self::plain(0x38);
    pub const RIGHT_ALT: Self = Self::extended(0x38);
    pub const WIN: Self = Self::extended(0x5B);
    pub const RIGHT_WIN: Self = Self::extended(0x5C);
    pub const C: Self = Self::plain(0x2E);
    pub const ENTER: Self = Self::plain(0x1C);

    const fn plain(code: u16) -> Self {
        Self {
            code,
            extended: false,
        }
    }

    const fn extended(code: u16) -> Self {
        Self {
            code,
            extended: true,
        }
    }

    /// Reads a `MAPVK_VK_TO_VSC_EX` result, whose high byte is the prefix
    /// of an extended key; `None` when the key has no single scan code
    #[must_use]
    pub fn from_mapped(mapped: u32) -> Option<Self> {
        let [_, _, prefix, code] = mapped.to_be_bytes();
        match (prefix, code) {
            (_, 0) => None,
            (0, code) => Some(Self::plain(u16::from(code))),
            (0xE0, code) => Some(Self::extended(u16::from(code))),
            _ => None,
        }
    }
}

/// The `RegisterHotKey` modifier flags for `modifiers`, without repeats
#[must_use]
pub fn hotkey_modifiers(modifiers: Modifiers) -> u32 {
    [
        (Modifiers::ALT, hotkey_flags::ALT),
        (Modifiers::CTRL, hotkey_flags::CONTROL),
        (Modifiers::SHIFT, hotkey_flags::SHIFT),
        (Modifiers::SUPER, hotkey_flags::WIN),
    ]
    .into_iter()
    .filter(|(modifier, _)| modifiers.contains(*modifier))
    .fold(hotkey_flags::NO_REPEAT, |flags, (_, flag)| flags | flag)
}

/// The virtual-key code of `key` on a US layout, or `None` for a character
/// with no key of its own
#[must_use]
pub fn virtual_key(key: Key) -> Option<u16> {
    Some(match key {
        Key::Character(character) => return character_key(character),
        Key::Function(number @ 1..=24) => {
            0x70_u16.checked_add(u16::from(number))?.checked_sub(1)?
        }
        Key::Function(_) => return None,
        Key::Escape => 0x1B,
        Key::Enter => 0x0D,
        Key::Space => 0x20,
        Key::Tab => 0x09,
        Key::Backspace => 0x08,
        Key::Delete => 0x2E,
        Key::Insert => 0x2D,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::Up => 0x26,
        Key::Down => 0x28,
        Key::Left => 0x25,
        Key::Right => 0x27,
    })
}

fn character_key(character: char) -> Option<u16> {
    let ascii = u8::try_from(character).ok()?;
    Some(match ascii {
        b'a'..=b'z' => u16::from(ascii.to_ascii_uppercase()),
        b'0'..=b'9' => u16::from(ascii),
        b';' => 0xBA,
        b'=' => 0xBB,
        b',' => 0xBC,
        b'-' => 0xBD,
        b'.' => 0xBE,
        b'/' => 0xBF,
        b'`' => 0xC0,
        b'[' => 0xDB,
        b'\\' => 0xDC,
        b']' => 0xDD,
        b'\'' => 0xDE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_punctuation_have_us_virtual_keys() {
        assert_eq!(virtual_key(Key::Character('d')), Some(0x44));
        assert_eq!(virtual_key(Key::Character('7')), Some(0x37));
        assert_eq!(virtual_key(Key::Character('/')), Some(0xBF));
        assert_eq!(virtual_key(Key::Character('D')), None);
        assert_eq!(virtual_key(Key::Character('é')), None);
    }

    #[test]
    fn function_keys_cover_f1_to_f24() {
        assert_eq!(virtual_key(Key::Function(1)), Some(0x70));
        assert_eq!(virtual_key(Key::Function(24)), Some(0x87));
        assert_eq!(virtual_key(Key::Function(0)), None);
        assert_eq!(virtual_key(Key::Function(25)), None);
    }

    #[test]
    fn mapped_scan_codes_keep_the_extended_prefix() {
        assert_eq!(ScanCode::from_mapped(0x1D), Some(ScanCode::CONTROL));
        assert_eq!(ScanCode::from_mapped(0xE038), Some(ScanCode::RIGHT_ALT));
        assert_eq!(ScanCode::from_mapped(0), None);
        assert_eq!(ScanCode::from_mapped(0xE11D), None);
    }

    #[test]
    fn hotkey_flags_never_repeat() {
        assert_eq!(hotkey_modifiers(Modifiers::NONE), hotkey_flags::NO_REPEAT);
        assert_eq!(
            hotkey_modifiers(Modifiers::CTRL | Modifiers::SHIFT),
            hotkey_flags::NO_REPEAT | hotkey_flags::CONTROL | hotkey_flags::SHIFT
        );
    }
}
