//! The line above the listings: their count or what is wrong with it, the
//! league and the order

use iced::{Alignment, Length, alignment::Horizontal, widget::row};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::price::{Message, card::Card, text};

/// The status, then the league and the listings' order
pub(super) fn meta<'a>(theme: &SiftTheme, card: &Card) -> Element<'a, Message> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let status = text::status(card)
        .map(|(status, class)| Label::new(theme, FontRole::Value, size, status).class(class));
    let order = Label::new(
        theme,
        FontRole::Body,
        size,
        format!("{} · Lowest price first", card.league.0),
    )
    .class(TextClass::Dim)
    .width(Length::Fill)
    .align(Horizontal::Right)
    .wrapping();
    row![status, order]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center)
        .into()
}
