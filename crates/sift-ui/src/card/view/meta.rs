//! The line above the listings: their count, the league and the order

use iced::{Alignment, Length, alignment::Horizontal, widget::row};
use sift_core::price_check::Prices;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{SiftTheme, TextClass},
    widget::Label,
};

use crate::card::{CardMessage, model};

/// The listing count, then the league and the listings' order
pub(super) fn meta<'a>(
    theme: &SiftTheme,
    prices: &Prices,
    league: &str,
) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let count = model::count(prices)
        .map(|count| Label::new(theme, FontRole::Value, size, count).class(TextClass::Body));
    let order = Label::new(
        theme,
        FontRole::Body,
        size,
        format!("{league} · Lowest price first"),
    )
    .class(TextClass::Dim)
    .width(Length::Fill)
    .align(Horizontal::Right)
    .wrapping();
    row![count, order]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center)
        .padding([t.space.md.0, 0.0])
        .into()
}
