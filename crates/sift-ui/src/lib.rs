//! Layer 4 views projected from core snapshots
use iced::{
    Center, Element, Fill,
    widget::{container, row, text},
};
use sift_core::AppSnapshot;
use sift_widgets::{Marker, theme::color};

#[must_use]
pub fn view(snapshot: &AppSnapshot) -> Element<'_, ()> {
    let tokens = sift_theme::tokens(snapshot.game);
    let accent = color(tokens.color.accent);
    let marker: Element<'_, ()> = Element::new(Marker(accent));
    container(
        row![marker, text(snapshot.game.to_string()).color(accent)]
            .spacing(tokens.space.lg.0)
            .align_y(Center),
    )
    .center(Fill)
    .into()
}
