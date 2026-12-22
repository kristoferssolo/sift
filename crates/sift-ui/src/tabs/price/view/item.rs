//! The item's name, base type, loot filter verdict and estimated price

use iced::{
    Alignment, Length,
    widget::{button, column, container, row},
};
use sift_core::price_check::Estimate;
use sift_filter::Visibility;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::price::{Message, card::Card, metrics::Metrics, text};

/// The raised band with the item's name in its rarity colour, its base type,
/// the loot filter verdict and the estimate
pub(super) fn item<'a>(theme: &SiftTheme, metrics: Metrics, card: &Card) -> Element<'a, Message> {
    let t = theme.tokens();
    let art = (!metrics.compact).then(|| {
        container(icons::art(t.art.item_width, t.art.item_height))
            .center_x(t.art.well_width.0)
            .center_y(t.art.well_height.0)
            .class(ContainerClass::Well)
    });
    let name = Label::display(theme, card.name.as_str())
        .class(card.rarity)
        .wrapping();
    let base = card.base.as_deref().map(|base| {
        Label::new(theme, FontRole::Body, t.typography.label_size.0, base)
            .class(TextClass::Dim)
            .wrapping()
    });
    let names = column![name, base].width(Length::Fill);
    let verdict = card
        .verdict
        .map(|verdict| verdict_button(theme, metrics, verdict));
    let price = card.estimate.as_ref().map(|price| estimate(theme, price));
    container(
        row![art, names, verdict, price]
            .spacing(t.space.lg.0)
            .align_y(Alignment::Center)
            .padding([t.space.md.0, metrics.pad_x]),
    )
    .class(ContainerClass::Raised)
    .into()
}

/// The loot filter verdict, which leads to the rule that decided it
fn verdict_button<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    verdict: Visibility,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let (handle, label, class) = match verdict {
        Visibility::Show => (icons::shown(), "Shown", TextClass::Positive),
        Visibility::Minimal => (icons::shown(), "Minimal", TextClass::Dim),
        Visibility::Hide => (icons::hidden(), "Hidden", TextClass::Negative),
    };
    let leads_on =
        (!metrics.compact).then(|| icons::icon(icons::chevron_right(), t.icon.sm, class));
    let content = row![
        icons::icon(handle, t.icon.md, class),
        Label::new(theme, FontRole::Body, t.typography.label_size.0, label).class(class),
        leads_on,
    ]
    .spacing(t.space.xs.0)
    .align_y(Alignment::Center);
    button(content)
        .padding([t.space.xs.0, 0.0])
        .class(ButtonClass::Ghost)
        .on_press(Message::EditRule)
        .into()
}

/// The estimated price above the source it must credit
fn estimate<'a>(theme: &SiftTheme, estimate: &Estimate) -> Element<'a, Message> {
    let ty = &theme.tokens().typography;
    let value = text::estimate(estimate);
    column![
        Label::new(theme, FontRole::Price, ty.estimate_size.0, value).class(TextClass::Accent),
        Label::new(theme, FontRole::Body, ty.caption_size.0, estimate.credit)
            .class(TextClass::Disabled),
    ]
    .align_x(Alignment::End)
    .into()
}
