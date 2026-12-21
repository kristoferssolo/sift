//! Errors shared by every platform trait
use std::error::Error;

use thiserror::Error;

use crate::input::HotkeyId;

/// A platform feature that a backend may lack
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Feature {
    Tracking,
    Hotkeys,
    Injection,
    Clipboard,
    FocusControl,
}

/// Why a platform operation failed
#[derive(Debug, Error)]
pub enum PlatformError {
    /// The active backend cannot do this at all; see its `Capabilities`
    #[error("the active platform backend does not support {0:?}")]
    Unsupported(Feature),
    /// Injection and game-scoped actions refuse unless the game has focus
    #[error("the game window does not have keyboard focus")]
    GameNotFocused,
    /// Another application already owns the chord
    #[error("hotkey {0:?} is already taken")]
    HotkeyConflict(HotkeyId),
    /// A transient condition, such as another process holding the clipboard
    #[error("the platform resource is busy")]
    Busy,
    /// The native call failed
    #[error("platform backend failure")]
    Backend(#[source] Box<dyn Error + Send + Sync>),
}
