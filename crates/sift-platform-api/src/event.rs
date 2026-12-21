//! The event stream from backends to `sift-core`
use std::sync::Arc;

use thiserror::Error;

use crate::{
    clipboard::{ClipboardOwner, ClipboardSequence},
    geometry::Output,
    input::HotkeyPress,
    window::WindowEvent,
};

/// Everything a backend reports
///
/// Not `Clone`: a [`HotkeyPress`] carries the single-use [`KeyPress`]
/// token that pays for one injection.
///
/// [`KeyPress`]: crate::input::KeyPress
#[derive(Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    Window(WindowEvent),
    /// The full set of outputs after any change
    Outputs(Vec<Output>),
    /// Keyboard focus entered or left one of Sift's own surfaces
    ///
    /// Reported by whoever owns the surfaces (the shell, or the adapter that
    /// presents them). The facade consumes it for focus arbitration and does
    /// not forward it.
    OverlayFocus {
        focused: bool,
    },
    Hotkey(HotkeyPress),
    /// The clipboard changed; the sequence is `None` when the backend has no
    /// sequence numbers
    ///
    /// Every backend with [`ClipboardAccess::Unfocused`] reports changes,
    /// including its own writes, which carry [`ClipboardOwner::Sift`].
    ///
    /// [`ClipboardAccess::Unfocused`]: crate::capabilities::ClipboardAccess::Unfocused
    ClipboardChanged {
        sequence: Option<ClipboardSequence>,
        owner: ClipboardOwner,
    },
}

/// Why a sink refused an event
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SinkError {
    /// The consumer is behind; the event was dropped
    #[error("the event sink is full")]
    Full,
    /// The consumer is gone; the backend should stop
    #[error("the event sink is closed")]
    Closed,
}

/// Where backends push events
///
/// `push` never blocks: adapters run on OS threads whose event loops must
/// keep turning. `sift-core` wraps a bounded channel in a sink.
pub trait EventSink: Send + Sync {
    /// Delivers one event without blocking
    ///
    /// # Errors
    ///
    /// Returns [`SinkError::Full`] when the consumer is behind and
    /// [`SinkError::Closed`] when it is gone.
    fn push(&self, event: PlatformEvent) -> Result<(), SinkError>;
}

/// A sink shared between a backend and its worker threads
pub type SharedSink = Arc<dyn EventSink>;
