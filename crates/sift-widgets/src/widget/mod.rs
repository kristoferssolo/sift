//! Widgets for the Sift look: the flat panel, hairline rules and labels
mod label;
mod panel;

pub use label::{Label, TextShadow};
pub use panel::{hairline, padding as panel_padding, panel};
