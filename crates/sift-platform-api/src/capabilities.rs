//! What the active backend can do
//!
//! Features degrade from these values, never from backend names.

/// How Sift's surfaces are presented
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Presentation {
    /// A normal decorated desktop window
    RegularWindow,
    /// A borderless surface stacked above the game
    Overlay,
}

/// How clicks pass through transparent parts of a surface
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClickThrough {
    /// The whole surface takes clicks
    None,
    /// Only reported interactive regions take clicks
    Regions,
}

/// How precisely the game window is tracked
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tracking {
    None,
    /// Focus and lifecycle, no position
    FocusOnly,
    /// Focus and the output the game is on
    OutputOnly,
    /// Focus and the exact client area
    Exact,
}

/// How hotkeys reach Sift
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyMode {
    None,
    /// Bound outside Sift, for example in the compositor, and delivered
    /// through `sift ctl`
    External,
    /// Delivered by the backend only while the game is focused
    FocusScoped,
    /// Delivered by the backend whatever has focus
    Global,
}

/// When the clipboard can be read
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipboardAccess {
    None,
    /// Only while a Sift surface has focus
    Focused,
    /// Whatever has focus, as the copy flow needs
    Unfocused,
}

/// What the active backend supports
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Capabilities {
    pub presentation: Presentation,
    pub click_through: ClickThrough,
    pub tracking: Tracking,
    pub hotkeys: HotkeyMode,
    pub clipboard: ClipboardAccess,
    /// Clipboard reads and change events carry sequence numbers
    pub clipboard_sequence: bool,
    /// The backend can type an `Injection` into the game
    pub injection: bool,
    /// The backend can move keyboard focus between Sift and the game
    pub focus_control: bool,
}

/// A platform backend
pub trait Backend {
    /// What this backend can do in the current session
    fn capabilities(&self) -> Capabilities;
}
