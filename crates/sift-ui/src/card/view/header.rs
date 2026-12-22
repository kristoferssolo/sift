//! The header: game and close
//!
//! The tabbed window's header replaces it once U3 brings the tab bar.

use iced::{
    Alignment, Length,
    alignment::Horizontal,
    widget::{button, container, row, space},
};
use sift_game::Game;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, SiftTheme},
    widget::Label,
};

use crate::card::{CardMessage, metrics::Metrics, model};

/// The game selector and the close button
pub(super) fn header<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    game: Game,
) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let game = Label::new(
        theme,
        FontRole::Value,
        t.typography.label_size.0,
        model::game_label(game),
    );
    let game = button(container(game).center_y(Length::Fill))
        .height(t.control.height.0)
        .padding([0.0, t.space.md.0])
        .class(ButtonClass::Secondary)
        .on_press(CardMessage::SelectGame);
    let close = Label::new(theme, FontRole::Value, t.typography.title_size.0, "×")
        .width(t.toggle.width.0)
        .align(Horizontal::Center);
    let close = button(container(close).center_y(Length::Fill))
        .height(t.control.height.0)
        .padding(0)
        .class(ButtonClass::Ghost)
        .on_press(CardMessage::Close);
    row![game, space::horizontal(), close]
        .align_y(Alignment::Center)
        .padding([t.space.sm.0, metrics.pad_x])
        .into()
}
