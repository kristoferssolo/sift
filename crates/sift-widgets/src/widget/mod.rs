//! Widgets for the Sift look: the flat panel, hairline rules, labels and
//! the layout of the floating window
mod fill;
mod floating;
mod label;
mod panel;

pub use fill::Fill;
pub use floating::Floating;
pub use label::{Label, TextShadow};
pub use panel::{hairline, padding as panel_padding, panel};
