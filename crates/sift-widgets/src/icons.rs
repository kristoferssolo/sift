//! Symbolic icons, drawn for Sift, and its logo
//!
//! Each symbolic icon is a black stroke on a 24 by 24 grid; the svg catalog
//! tints it with the colour of the text beside it. The logo and the item
//! placeholder keep their own colours.

use std::sync::LazyLock;

use iced::widget::svg::{Handle, Svg};
use sift_theme::Px;

use crate::{Element, theme::TextClass};

/// Each icon's handle by name
///
/// One static handle per icon: a handle's id hashes its bytes, so building
/// them once keeps views from rehashing
macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident = $svg:expr;)+) => {$(
        $(#[$doc])*
        #[must_use]
        pub fn $name() -> Handle {
            static HANDLE: LazyLock<Handle> = LazyLock::new(|| Handle::from_memory($svg));
            HANDLE.clone()
        }
    )+};
}

/// The strokes of a symbolic icon as an svg document
macro_rules! strokes {
    ($path:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
            $path,
            r#""/></svg>"#
        )
        .as_bytes()
    };
}

icons! {
    /// The Sift logo
    logo = include_bytes!("../../../assets/icons/sift.svg").as_slice();
    /// Body armour in greys, in the place of item art
    item_art = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 48"><path fill="#697382" d="M2 11 11 4l9 5 9-5 9 7-3 9-5-1 3 23-13 4-13-4 3-23-5 1Z"/><path fill="#495360" d="m11 4 9 5 9-5-3 10-6 6-6-6ZM10 19l10 5 10-5 3 23-13 4-13-4Z"/><path fill="#939cac" d="M2 11 11 4l3 10-9 6Zm36 0-9-7-3 10 9 6Z"/></svg>"##.as_slice();
    /// A price tag
    price = strokes!("M3 4h9l9 9-8 8-10-10ZM8 8h.1M8 7a1 1 0 1 0 .1 0");
    /// A funnel
    filter = strokes!("M3 5h18l-7 8v6l-4 2v-8Z");
    /// A bar chart
    economy = strokes!("M4 4v16h17M8 16v-4m5 4V6m5 10V9");
    /// A dot and an asterisk
    regex = strokes!("M5 18h.2M12 4v12m-5-9 10 6M7 13l10-6M4 18a1 1 0 1 0 2 0 1 1 0 1 0-2 0");
    /// A clock that turns back
    history = strokes!("M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v6l3 2");
    /// Two sliders
    settings = strokes!("M3 7h3m5 0h10M3 17h10m5 0h3M6 7a2.5 2.5 0 1 1 5 0 2.5 2.5 0 1 1-5 0m7 10a2.5 2.5 0 1 1 5 0 2.5 2.5 0 1 1-5 0");
    /// A cross
    close = strokes!("m6 6 12 12M6 18 18 6");
    /// An open eye: the loot filter shows the item
    shown = strokes!("M2 12Q12-3 22 12Q12 27 2 12Zm7 0a3 3 0 1 0 6 0 3 3 0 1 0-6 0");
    /// A struck-through eye: the loot filter hides the item
    hidden = strokes!("M2 12Q12-3 22 12Q12 27 2 12Zm7 0a3 3 0 1 0 6 0 3 3 0 1 0-6 0M4 20 20 4");
    /// Leads elsewhere, or opens a closed row
    chevron_right = strokes!("m9 6 6 6-6 6");
    /// Closes an open row
    chevron_down = strokes!("m6 9 6 6 6-6");
    /// A magnifying glass
    search = strokes!("M16 16l5 5M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0");
    /// An arrow out of a box: opens in the browser
    external = strokes!("M14 4h6v6M20 4 10 14M10 5H4v15h15v-6");
    /// A page with a folded corner
    file = strokes!("M5 3h10l4 4v14H5ZM14 3v5h5M9 12h6m-6 4h6");
    /// A floppy disk
    save = strokes!("M4 4h13l3 3v13H4ZM8 4v6h8V4M8 20v-6h8v6");
    /// An arrow that turns back
    undo = strokes!("M8 5 4 9l4 4M4 9h10a5 5 0 0 1 0 10H9");
    /// An arrow that turns forward
    redo = strokes!("m16 5 4 4-4 4M20 9H10a5 5 0 0 0 0 10h5");
    /// An arrow that leads back
    back = strokes!("M20 12H4m6-6-6 6 6 6");
    /// A tick
    check = strokes!("m4 12 5 5L20 6");
    /// Two sheets of paper
    copy = strokes!("M9 8h11v13H9zM15 5V3H4v13h2");
    /// A bin
    delete = strokes!("M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5m4-5v5");
    /// A speech bubble
    whisper = strokes!("M3 5h18v12H9l-6 4Z");
}

/// A symbolic icon `size` wide and high, tinted like text of `class`
#[must_use]
pub fn icon<'a, Message: 'a>(handle: Handle, size: Px, class: TextClass) -> Element<'a, Message> {
    picture(handle, size, size, class)
}

/// The placeholder for an item's art
#[must_use]
pub fn art<'a, Message: 'a>(width: Px, height: Px) -> Element<'a, Message> {
    picture(item_art(), width, height, TextClass::Inherit)
}

/// `handle` at a fixed size; [`TextClass::Inherit`] keeps its own colours
#[must_use]
pub fn picture<'a, Message: 'a>(
    handle: Handle,
    width: Px,
    height: Px,
    class: TextClass,
) -> Element<'a, Message> {
    Svg::new(handle)
        .width(width.0)
        .height(height.0)
        .class(class)
        .into()
}
