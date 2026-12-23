//! The chips above the mods and the buttons below them

use iced::{
    Alignment, Length,
    widget::{Row, button, container, row},
};
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::{
    parts::control,
    price::{Message, card::Card, chips::chips},
};

/// The chips of the search, on further lines where one is too short
pub(super) fn chip_row<'a>(theme: &SiftTheme, card: &Card) -> Element<'a, Message> {
    let t = theme.tokens();
    let check = card.id;
    row(chips(&card.query).into_iter().map(move |chip| {
        let size = t.typography.label_size.0;
        button(Label::new(theme, FontRole::Body, size, chip.label))
            .padding([t.space.sm.0, t.space.md.0])
            .class(ButtonClass::Chip { on: chip.on })
            .on_press(Message::ToggleChip(check, chip.filter))
            .into()
    }))
    .spacing(t.space.sm.0)
    .wrap()
    .into()
}

/// Leads back to the history a past check was opened from
pub(super) fn back<'a>(theme: &SiftTheme) -> Element<'a, Message> {
    let t = theme.tokens();
    let label = Label::new(theme, FontRole::Body, t.typography.label_size.0, "History");
    let content = row![
        icons::icon(icons::back(), t.icon.sm, TextClass::Body),
        label
    ]
    .spacing(t.space.sm.0)
    .align_y(Alignment::Center);
    let button = button(container(content).center_y(Length::Fill))
        .padding([0.0, t.control.pad_x.0])
        .height(t.control.row_height.0)
        .class(ButtonClass::Secondary);
    control(button, Some(Message::History)).into()
}

/// Search, as wide as it can be, and Open in Trade, whose icon points away;
/// both off while a mod's bounds are no range
pub(super) fn actions<'a>(theme: &SiftTheme, usable: bool) -> Element<'a, Message> {
    let t = theme.tokens();
    let label = |text: &str| Label::new(theme, FontRole::Value, t.typography.label_size.0, text);
    let content =
        |parts: Row<'a, Message, SiftTheme>| parts.spacing(t.space.sm.0).align_y(Alignment::Center);
    let tint = |class| if usable { class } else { TextClass::Disabled };
    let search = content(row![
        icons::icon(icons::search(), t.icon.md, tint(TextClass::OnAccent)),
        label("Search"),
    ]);
    let trade = content(row![
        label("Open in Trade"),
        icons::icon(icons::external(), t.icon.md, tint(TextClass::Body)),
    ]);
    row![
        button(container(search).center(Length::Fill))
            .width(Length::Fill)
            .padding(0)
            .height(t.control.action_height.0)
            .class(ButtonClass::Primary)
            .on_press_maybe(usable.then_some(Message::Search)),
        button(container(trade).center_y(Length::Fill))
            .padding([0.0, t.space.xl.0])
            .height(t.control.action_height.0)
            .class(ButtonClass::Secondary)
            .on_press_maybe(usable.then_some(Message::OpenTrade)),
    ]
    .spacing(t.space.md.0)
    .into()
}
