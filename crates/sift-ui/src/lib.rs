//! Layer 4 views projected from core snapshots
use iced::{
    Center, Color, Element, Fill,
    widget::{container, row, text},
};
use sift_core::AppSnapshot;
use sift_theme::palette;
use sift_widgets::Marker;

#[must_use]
pub fn view(snapshot: &AppSnapshot) -> Element<'_, ()> {
    let tokens = palette(snapshot.game);
    let sift_theme::Color(r, g, b) = tokens.accent;
    let accent = Color::from_rgb8(r, g, b);
    let marker: Element<'_, ()> = Element::new(Marker(accent));
    container(
        row![marker, text(snapshot.game.to_string()).color(accent)]
            .spacing(tokens.gap.0)
            .align_y(Center),
    )
    .center(Fill)
    .into()
}
