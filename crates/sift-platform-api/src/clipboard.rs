//! Clipboard access
use crate::error::PlatformError;

/// A clipboard change counter, such as Windows' clipboard sequence number
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClipboardSequence(pub u64);

/// Text read from the clipboard
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardText {
    pub text: String,
    /// The sequence the text was read at, when the backend has sequence numbers
    pub sequence: Option<ClipboardSequence>,
}

/// Reads and writes clipboard text
///
/// Retries, staleness checks and restoring the user's clipboard are
/// `sift-core` policy; implementations make one attempt per call.
pub trait Clipboard {
    /// Reads the current text
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError::Busy`] while another process holds the
    /// clipboard and [`PlatformError::Unsupported`] when the backend has no
    /// clipboard.
    fn read_text(&mut self) -> Result<Option<ClipboardText>, PlatformError>;

    /// Replaces the clipboard with `text`
    ///
    /// # Errors
    ///
    /// Same as [`Clipboard::read_text`].
    fn write_text(&mut self, text: &str) -> Result<(), PlatformError>;
}
