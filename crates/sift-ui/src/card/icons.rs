//! The card's symbolic icons, drawn for Sift
//!
//! Each icon is a black stroke on a 24 by 24 grid; the svg catalog tints it
//! with the colour of the text beside it.

use std::sync::LazyLock;

use iced::widget::svg::{self, Handle};
use sift_widgets::{
    Element,
    theme::{SiftTheme, TextClass},
};

use crate::card::CardMessage;

const SHOWN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12Q12 -3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3.3"/></svg>"#;

const HIDDEN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12Q12 -3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3.3"/><path d="M4 20L20 4"/></svg>"#;

// One handle per icon: a handle's id hashes its bytes, so building them once
// keeps views from rehashing
static SHOWN_HANDLE: LazyLock<Handle> = LazyLock::new(|| Handle::from_memory(SHOWN));
static HIDDEN_HANDLE: LazyLock<Handle> = LazyLock::new(|| Handle::from_memory(HIDDEN));

/// An open eye: the loot filter shows the item
pub(super) fn shown() -> Handle {
    SHOWN_HANDLE.clone()
}

/// A struck-through eye: the loot filter hides the item
pub(super) fn hidden() -> Handle {
    HIDDEN_HANDLE.clone()
}

/// `handle` at the small icon size, tinted like text of `class`
pub(super) fn icon<'a>(
    theme: &SiftTheme,
    handle: Handle,
    class: TextClass,
) -> Element<'a, CardMessage> {
    let size = theme.tokens().icon.sm.0;
    svg::Svg::new(handle)
        .width(size)
        .height(size)
        .class(class)
        .into()
}
