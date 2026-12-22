//! The overlay host and the physical layout it applies
//!
//! [`host`] and [`layout`] build everywhere; the windows they drive are
//! Windows-only.
pub mod host;
pub mod layout;
#[cfg(target_os = "windows")]
mod win32;

#[cfg(target_os = "windows")]
pub use crate::overlay::win32::open_overlay;
