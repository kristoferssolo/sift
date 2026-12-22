//! Layer 4 views projected from core snapshots
//!
//! The UI is runner-agnostic: it declares its surfaces as `SurfaceSpec` data,
//! renders one view per surface and marks interactive content for the
//! [`regions::InteractiveRegions`] operation. It never imports `iced::window`
//! or a shell ([ADR 0004](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0004-shell-architecture.md)).
//!
//! The overlay shows the tabbed window, themed by [`SiftTheme`] and set in
//! the bundled [`FONTS`]. Each tab is a module of its own under [`tabs`].
pub mod regions;
mod surfaces;
pub mod tabs;

pub use sift_widgets::{fonts::ALL as FONTS, theme::SiftTheme};

pub use crate::surfaces::{Effect, Message, OVERLAY, Response, Ui};
