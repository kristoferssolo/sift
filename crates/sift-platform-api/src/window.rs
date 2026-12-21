//! Game window tracking
use crate::{error::PlatformError, geometry::Placement};

/// Opaque id of one tracked game window; backends map it to a native handle
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameWindowId(pub u64);

/// A change in the game window's lifecycle
///
/// A backend reports what it observes. The `sift-platform` facade turns raw
/// focus changes into arbitrated ones before `sift-core` sees them, so
/// keyboard focus moving into a Sift surface does not count as leaving the
/// game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowEvent {
    /// A game window was found
    ///
    /// `title` is the window title the backend matched; `sift-core` derives
    /// the game from it. `fullscreen` is `None` when the backend cannot tell.
    Attached {
        window: GameWindowId,
        title: String,
        placement: Placement,
        fullscreen: Option<bool>,
    },
    /// The window moved, was resized or changed output
    Moved {
        window: GameWindowId,
        placement: Placement,
    },
    /// The window gained or lost keyboard focus
    Focus { window: GameWindowId, focused: bool },
    /// The window was minimised or restored
    Minimized {
        window: GameWindowId,
        minimized: bool,
    },
    /// The window entered or left fullscreen
    Fullscreen {
        window: GameWindowId,
        fullscreen: bool,
    },
    /// The window closed or stopped matching the game
    Detached { window: GameWindowId },
}

impl WindowEvent {
    /// The window this event is about
    #[must_use]
    pub const fn window(&self) -> GameWindowId {
        match self {
            Self::Attached { window, .. }
            | Self::Moved { window, .. }
            | Self::Focus { window, .. }
            | Self::Minimized { window, .. }
            | Self::Fullscreen { window, .. }
            | Self::Detached { window } => *window,
        }
    }
}

/// Finds the game window and follows it, pushing [`WindowEvent`]s into the
/// sink the backend was built with
pub trait GameWindowTracker {
    /// Starts tracking; calling it while running is a no-op
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the backend cannot track windows or its
    /// connection fails.
    fn start(&mut self) -> Result<(), PlatformError>;

    /// Stops tracking and releases native resources
    fn stop(&mut self);
}
