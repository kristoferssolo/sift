//! Layer 6 winit host on iced running on the application-owned Tokio runtime
//!
//! On macOS each surface the UI declares is a regular desktop window. On
//! Windows, [`overlay::host::OverlayHost`] presents surfaces as styled overlay
//! windows; the X11 overlay host arrives with its platform task.

pub mod executor;
pub mod overlay;
mod regular_window;

#[cfg(feature = "perf-probe")]
pub use crate::regular_window::PerfProbe;
pub use crate::regular_window::RegularWindow;
