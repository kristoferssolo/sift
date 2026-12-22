//! Layer 6 host contract, surface diffing and runtime selection
//!
//! See [ADR 0004](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0004-shell-architecture.md).
//! The UI declares the surfaces it wants as `SurfaceSpec` data and reports
//! interactive regions per surface; [`Surfaces`] diffs them against what is
//! live and drives a platform [`SurfaceHost`] with only the changes.
mod diff;
mod link;
mod surfaces;

pub use crate::{
    diff::{SurfaceChange, SurfaceUpdate, diff},
    link::open_link,
    surfaces::{SurfaceHost, Surfaces},
};

/// A platform host that owns the event loop and presents the UI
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
