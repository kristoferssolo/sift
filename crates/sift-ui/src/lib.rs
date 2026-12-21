//! Layer 4 views projected from core snapshots
use iced::{
    Center, Color, Element, Fill,
    widget::{container, row, text},
};
use sift_core::AppSnapshot;
use sift_widgets::Marker;

#[must_use]
pub fn view(snapshot: &AppSnapshot) -> Element<'_, ()> {
    let tokens = sift_theme::tokens(snapshot.game);
    let sift_theme::Color { r, g, b, a } = tokens.color.accent;
    let accent = Color::from_rgba8(r, g, b, f32::from(a) / 255.0);
    let marker: Element<'_, ()> = Element::new(Marker(accent));
    container(
        row![marker, text(snapshot.game.to_string()).color(accent)]
            .spacing(tokens.space.lg.0)
            .align_y(Center),
    )
    .center(Fill)
    .into()
}
