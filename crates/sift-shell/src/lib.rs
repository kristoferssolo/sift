//! Layer 6 host contract and runtime selection
pub trait Shell {
    type Error;
    /// # Errors
    /// Returns the host error if the window or event loop fails
    fn run(self) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShellKind {
    RegularWindow,
}

#[must_use]
pub const fn select() -> ShellKind {
    ShellKind::RegularWindow
}
