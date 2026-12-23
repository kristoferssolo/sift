//! Hotkeys and input injection
use std::ops::BitOr;

use crate::error::PlatformError;

/// Opaque id that `sift-core` assigns to a binding and gets back on a press
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HotkeyId(pub u32);

/// A set of modifier keys
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1);
    pub const ALT: Self = Self(1 << 1);
    pub const SHIFT: Self = Self(1 << 2);
    /// The Windows, Command or Super key
    pub const SUPER: Self = Self(1 << 3);

    /// Whether every modifier in `other` is also in `self`
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The modifiers of both sets, as `|` gives them, for constants
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr for Modifiers {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.with(rhs)
    }
}

/// A key, named by what it means on a US layout
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// A letter, digit or punctuation key, lowercase
    Character(char),
    /// F1 to F24
    Function(u8),
    Escape,
    Enter,
    Space,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
}

/// Modifiers plus one key
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chord {
    pub modifiers: Modifiers,
    pub key: Key,
}

/// One game-scoped hotkey
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeyBinding {
    pub id: HotkeyId,
    pub chord: Chord,
}

/// Proof of one physical key press, spent by one injection
///
/// GGG allows one server-side action per user key press. A backend creates
/// exactly one token per press it delivers, and [`InputInjector::inject`]
/// takes it by value, so a press cannot pay for a second copy. The token is
/// deliberately neither `Clone` nor `Copy`.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyPress {
    sequence: u64,
}

impl KeyPress {
    /// Creates the token for one press; only backends call this
    #[must_use]
    pub const fn new(sequence: u64) -> Self {
        Self { sequence }
    }

    /// Monotonic per backend, so `sift-core` can drop stale presses
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }
}

/// A bound hotkey was pressed
#[derive(Debug, PartialEq, Eq)]
pub struct HotkeyPress {
    pub hotkey: HotkeyId,
    pub press: KeyPress,
}

/// Delivers game-scoped hotkeys as [`HotkeyPress`] events
pub trait HotkeyService {
    /// Replaces every binding
    ///
    /// Backends may deliver presses only while the game is focused (see
    /// `HotkeyMode`).
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::HotkeyConflict`] when another application owns
    /// a chord, and [`PlatformError::Unsupported`] when the backend has no
    /// hotkeys of its own.
    fn bind(&mut self, bindings: &[HotkeyBinding]) -> Result<(), PlatformError>;
}

/// The closed set of things Sift may type into the game
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Injection {
    /// The game's copy-item shortcut
    CopyItem,
    /// The game's advanced copy-item shortcut
    CopyItemAdvanced,
    /// Opens chat, types one line and sends it
    ChatText(String),
}

/// Types one [`Injection`] into the game
pub trait InputInjector {
    /// Sends `injection`, spending `press`
    ///
    /// Implementations release every modifier they pressed, even on failure.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::GameNotFocused`] unless the game has keyboard
    /// focus, and [`PlatformError::Unsupported`] when the backend cannot
    /// inject.
    fn inject(&mut self, injection: Injection, press: KeyPress) -> Result<(), PlatformError>;

    /// Releases every modifier this injector pressed and still holds
    ///
    /// Never releases a modifier the user holds physically, and spends no
    /// [`KeyPress`] because it sends nothing to the game's server. `sift-core`
    /// calls it after every injection attempt, so a modifier stuck by a
    /// failed or interrupted sequence cannot outlive the capture.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Backend`] when the native call fails.
    fn release_modifiers(&mut self) -> Result<(), PlatformError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_sets_contain_their_members() {
        let chord = Modifiers::CTRL | Modifiers::ALT;
        assert!(chord.contains(Modifiers::CTRL));
        assert!(chord.contains(Modifiers::ALT | Modifiers::CTRL));
        assert!(!chord.contains(Modifiers::SHIFT));
        assert!(chord.contains(Modifiers::NONE));
    }
}
