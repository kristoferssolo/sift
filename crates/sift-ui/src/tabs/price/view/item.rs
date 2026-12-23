//! The item's name, base type, loot filter verdict and estimated price

use iced::{
    Alignment,
    widget::{button, container, row},
};
use sift_filter::Visibility;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::{
    parts,
    price::{Message, card::Card, clock, metrics::Metrics, text},
};

/// The raised band with the item's name in its rarity colour, its base type,
/// the loot filter verdict and the estimate
///
/// A past check opened again shows its old price, dim and with its age, until
/// there is a current estimate.
pub(super) fn item<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    card: &Card,
    now: u64,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let art = parts::art(theme, metrics);
    let names = parts::names(theme, &card.name, card.rarity, card.base.as_deref());
    let verdict = card
        .verdict
        .map(|verdict| verdict_button(theme, metrics, verdict));
    let current = card.estimate.as_ref();
    let price = current.map(|price| parts::estimate(theme, price));
    let price = price.or_else(|| {
        let earlier = card.earlier()?;
        let value = (text::shown(earlier.price.as_ref()), TextClass::Dim);
        let source = format!("Checked {}", clock::age(earlier.at, now));
        Some(parts::price(theme, value, source))
    });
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
