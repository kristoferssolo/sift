//! Moving keyboard focus between the game and Sift
use crate::error::PlatformError;

/// Who should hold keyboard focus
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusTarget {
    /// Sift's interactive surface, for text entry
    Overlay,
    /// The game window, after a Sift interaction ends
    Game,
}

/// Hands keyboard focus over on explicit interaction only, never on hover
pub trait FocusControl {
    /// Moves keyboard focus to `target`
    ///
    /// Returning focus to the game is skipped when the game is no longer the
    /// active context, so Sift never steals focus from another application.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Unsupported`] when the backend cannot move
    /// focus, and [`PlatformError::Backend`] when the window system refuses.
    fn focus(&mut self, target: FocusTarget) -> Result<(), PlatformError>;
}
