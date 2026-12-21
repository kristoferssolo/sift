//! Layer 6 winit host on iced running on the application-owned Tokio runtime
//!
//! On macOS each surface the UI declares is a regular desktop window; the
//! overlay hosts for X11 and Windows arrive with their platform tasks.

pub mod executor;
mod regular_window;

#[cfg(feature = "perf-probe")]
pub use crate::regular_window::PerfProbe;
pub use crate::regular_window::RegularWindow;
