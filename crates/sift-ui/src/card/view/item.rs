//! The item's name, base type and loot filter verdict

use iced::{
    Alignment, Length,
    widget::{column, container, row},
};
use sift_filter::Visibility;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::card::{Card, CardMessage, icons, metrics::Metrics};

/// The raised band with the item's name in its rarity colour, its base type
/// and the loot filter verdict
pub(super) fn item<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    card: &Card,
) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let ty = &t.typography;
    let name = Label::display(theme, card.name.as_str())
        .class(card.rarity)
        .wrapping();
    let base = card.base.as_deref().map(|base| {
        Label::new(theme, FontRole::Body, ty.label_size.0, base)
            .class(TextClass::Dim)
            .wrapping()
    });
    let names = column![name, base].width(Length::Fill);
    let verdict = card.verdict.map(|verdict| verdict_badge(theme, verdict));
    container(
        row![names, verdict]
            .spacing(t.space.lg.0)
            .align_y(Alignment::Center)
            .padding([t.space.md.0, metrics.pad_x]),
    )
    .class(ContainerClass::Raised)
    .into()
}

/// The small loot filter verdict: an eye and the visibility
fn verdict_badge<'a>(theme: &SiftTheme, verdict: Visibility) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let (handle, label, class) = match verdict {
        Visibility::Show => (icons::shown(), "Shown", TextClass::Positive),
        Visibility::Minimal => (icons::shown(), "Minimal", TextClass::Dim),
        Visibility::Hide => (icons::hidden(), "Hidden", TextClass::Negative),
    };
    row![
        icons::icon(theme, handle, class),
        Label::new(theme, FontRole::Body, t.typography.label_size.0, label).class(class),
    ]
    .spacing(t.space.xs.0)
    .align_y(Alignment::Center)
    .into()
}
