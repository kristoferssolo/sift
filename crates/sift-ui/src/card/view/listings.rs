//! The listings: price, item level and age, or why there are none

use iced::{
    Alignment, Length,
    widget::{Space, column, container, row},
};
use sift_core::price_check::Prices;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::card::{
    CardMessage,
    model::{self, LISTING_ROWS, ListingRow},
};

/// The cheapest listings, every second row raised
///
/// The listings always take the height of [`LISTING_ROWS`] rows, so the
/// card never jumps while prices load, after a failure or without matches.
pub(super) fn listings<'a>(theme: &SiftTheme, prices: &Prices) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let content: Element<'a, CardMessage> = match (model::notice(prices), prices) {
        (Some((text, class)), _) => {
            Label::new(theme, FontRole::Body, t.typography.label_size.0, text)
                .class(class)
                .wrapping()
                .into()
        }
        (None, Prices::Listed(results)) => {
            let rows = model::listing_rows(results).into_iter().enumerate();
            column(rows.map(|(index, listing)| {
                let class = if index % 2 == 0 {
                    ContainerClass::Transparent
                } else {
                    ContainerClass::Raised
                };
                container(listing_row(theme, listing)).class(class).into()
            }))
            .into()
        }
        (None, _) => Space::new().into(),
    };
    // A handful of rows converts exactly
    let rows = f32::from(u8::try_from(LISTING_ROWS).unwrap_or(u8::MAX));
    container(content)
        .width(Length::Fill)
        .height(row_height(theme) * rows)
        .into()
}

fn row_height(theme: &SiftTheme) -> f32 {
    let t = theme.tokens();
    t.listing.row_height.0 + t.space.md.0
}

/// Price, item level and age, 40%, 30% and 30% wide
fn listing_row<'a>(theme: &SiftTheme, listing: ListingRow) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let ty = &t.typography;
    let cell = |label: Label, portion| container(label).width(Length::FillPortion(portion));
    let price =
        Label::new(theme, FontRole::Price, ty.body_size.0, listing.price).class(TextClass::Accent);
    let level = Label::new(theme, FontRole::Numeric, ty.label_size.0, listing.level);
    let age = Label::new(theme, FontRole::Body, ty.label_size.0, listing.age).class(TextClass::Dim);
    row![cell(price, 4), cell(level, 3), cell(age, 3)]
        .height(row_height(theme))
        .align_y(Alignment::Center)
        .padding([0.0, t.space.md.0])
        .into()
}
