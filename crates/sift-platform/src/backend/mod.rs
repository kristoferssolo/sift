//! Backends that work on every OS
mod regular_window;
pub mod replay;

pub use crate::backend::regular_window::RegularWindow;
