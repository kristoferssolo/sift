//! The chips above the mods and the buttons below them

use iced::{
    Alignment, Length,
    widget::{Row, button, container, row},
};
use sift_trade::TradeQuery;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::price::{Message, chips::chips};

/// The chips of `query`, on further lines where one is too short
pub(super) fn chip_row<'a>(theme: &SiftTheme, query: &TradeQuery) -> Element<'a, Message> {
    let t = theme.tokens();
    row(chips(query).into_iter().map(|chip| {
        let size = t.typography.label_size.0;
        button(Label::new(theme, FontRole::Body, size, chip.label))
            .padding([t.space.sm.0, t.space.md.0])
            .class(ButtonClass::Chip { on: chip.on })
            .on_press(Message::ToggleChip(chip.filter))
            .into()
    }))
    .spacing(t.space.sm.0)
    .wrap()
    .into()
}

/// Search, as wide as it can be, and Open in Trade, whose icon points away
pub(super) fn actions<'a>(theme: &SiftTheme) -> Element<'a, Message> {
    let t = theme.tokens();
    let label = |text: &str| Label::new(theme, FontRole::Value, t.typography.label_size.0, text);
    let content =
        |parts: Row<'a, Message, SiftTheme>| parts.spacing(t.space.sm.0).align_y(Alignment::Center);
    let search = content(row![
        icons::icon(icons::search(), t.icon.md, TextClass::OnAccent),
        label("Search"),
    ]);
    let trade = content(row![
        label("Open in Trade"),
        icons::icon(icons::external(), t.icon.md, TextClass::Body),
    ]);
    row![
        button(container(search).center(Length::Fill))
            .width(Length::Fill)
            .padding(0)
            .height(t.control.action_height.0)
            .class(ButtonClass::Primary)
            .on_press(Message::Search),
        button(container(trade).center_y(Length::Fill))
            .padding([0.0, t.space.xl.0])
            .height(t.control.action_height.0)
            .class(ButtonClass::Secondary)
            .on_press(Message::OpenTrade),
    ]
    .spacing(t.space.md.0)
    .into()
}
