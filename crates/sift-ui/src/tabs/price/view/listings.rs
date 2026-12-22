//! The listings: one row each, the open one with its full item below

use iced::{
    Alignment, Length,
    widget::{
        Row, button, column, container, row,
        scrollable::{self, Viewport},
        space,
    },
};
use sift_trade::Listing;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Label, hairline},
};

use crate::tabs::{
    parts::scroll,
    price::{
        Message,
        card::Card,
        clock::age,
        listing::{self, Details},
        metrics::Metrics,
        text,
        view::reveal,
    },
};

/// Widths of the price, age and button columns, as in the mock
const COST_WIDTH: f32 = 94.0;
const AGE_WIDTH: f32 = 82.0;
const CONTACT_WIDTH: f32 = 94.0;
const COMPACT_CONTACT_WIDTH: f32 = 76.0;

/// The part of the width the rule between facts and mods takes
const RULE_WIDTH: f32 = 160.0;

/// The listings in the height that is left, or why there are none
pub(super) fn listings<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    card: &'a Card,
    now: u64,
) -> Element<'a, Message> {
    let t = theme.tokens();
    if let Some((text, class)) = text::notice(card, now) {
        let text = Label::new(theme, FontRole::Body, t.typography.label_size.0, text);
        return container(text.class(class).wrapping())
            .center_x(Length::Fill)
            .padding([t.space.xxl.0, t.space.md.0])
            .into();
    }
    let stale = card.is_stale();
    let rows = card.listings().enumerate().map(|(index, listing)| {
        let open = card.open.as_ref() == Some(&listing.id);
        let class = if index % 2 == 0 {
            ContainerClass::Transparent
        } else {
            ContainerClass::Stripe
        };
        let row = container(listing_row(
            theme,
            metrics,
            listing,
            Look { open, stale },
            now,
        ))
        .class(class);
        if open {
            container(column![row, details(theme, listing)])
                .id(reveal::OPEN_LISTING)
                .into()
        } else {
            row.into()
        }
    });
    let more = text::more(card.more(), now).map(|(text, class)| more(theme, text, class));
    let row_height = t.listing.row_height.0;
    scroll(theme, column(rows).push(more))
        .id(reveal::LISTINGS)
        .on_scroll(move |viewport| scrolled(viewport, row_height))
        .into()
}

/// The end is near with less than two rows below the visible ones
fn scrolled(viewport: Viewport, row_height: f32) -> Message {
    let scrollable::AbsoluteOffset { y: offset, .. } = viewport.absolute_offset();
    let below = viewport.content_bounds().height - viewport.bounds().height - offset;
    Message::Scrolled {
        offset,
        near_end: below < row_height * 2.0,
    }
}

/// How a listing's row shows
#[derive(Clone, Copy)]
struct Look {
    /// Its full item shows below
    open: bool,
    /// It is from another search than the controls show, so it is greyed out
    stale: bool,
}

/// Price, seller, age and the button that asks the seller to trade; the rest
/// of the row opens the full item
fn listing_row<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    listing: &Listing,
    Look { open, stale }: Look,
    now: u64,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let ty = &t.typography;
    let chevron = if open {
        icons::chevron_down()
    } else {
        icons::chevron_right()
    };
    let tint = |class| if stale { TextClass::Disabled } else { class };
    let art = (!metrics.compact).then(|| icons::art(t.art.row_width, t.art.row_height));
    let cost = listing.price.as_ref().map_or_default(text::price);
    let cost = Label::new(theme, FontRole::Price, ty.title_size.0, cost)
        .class(tint(TextClass::Accent))
        .wrapping();
    let seller = Label::new(
        theme,
        FontRole::Body,
        ty.label_size.0,
        listing.seller.account.as_str(),
    )
    .class(tint(TextClass::Body))
    .wrapping();
    let age = age(listing.listed.unix_seconds(), now);
    let age = Label::new(theme, FontRole::Body, ty.caption_size.0, age).class(tint(TextClass::Dim));
    let from: Element<'a, Message> = if metrics.compact {
        column![seller, age].width(Length::Fill).into()
    } else {
        Row::new()
            .push(container(seller).width(Length::Fill))
            .push(container(age).width(AGE_WIDTH))
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .into()
    };
    let content = row![
        icons::icon(chevron, t.icon.sm, TextClass::Dim),
        art,
        container(cost).width(COST_WIDTH),
        from,
        contact(theme, metrics, listing),
    ]
    .spacing(t.space.md.0)
    .height(Length::Fill)
    .align_y(Alignment::Center);
    button(content)
        .padding([0.0, t.space.md.0])
        .width(Length::Fill)
        .height(t.listing.row_height.0)
        .class(ButtonClass::Row { open })
        .on_press(Message::ToggleListing(listing.id.clone()))
        .into()
}

/// The Whisper button, or its space when the seller cannot be asked
fn contact<'a>(theme: &SiftTheme, metrics: Metrics, listing: &Listing) -> Element<'a, Message> {
    let t = theme.tokens();
    let width = if metrics.compact {
        COMPACT_CONTACT_WIDTH
    } else {
        CONTACT_WIDTH
    };
    if listing::whisper(listing).is_none() {
        return space().width(width).into();
    }
    let icon = (!metrics.compact).then(|| icons::icon(icons::whisper(), t.icon.sm, TextClass::Dim));
    let label = Label::new(theme, FontRole::Body, t.typography.label_size.0, "Whisper");
    let content = row![icon, label]
        .spacing(t.space.sm.0)
        .align_y(Alignment::Center);
    button(container(content).center(Length::Fill))
        .padding(0)
        .width(width)
        .height(t.control.row_height.0)
        .class(ButtonClass::Sunken)
        .on_press(Message::Whisper(listing.id.clone()))
        .into()
}

/// The full item, centred on a recessed band
fn details<'a>(theme: &SiftTheme, listing: &'a Listing) -> Element<'a, Message> {
    let t = theme.tokens();
    let ty = &t.typography;
    let details = Details::new(&listing.item);
    let line = |text: String, class| {
        Label::new(theme, FontRole::Body, ty.label_size.0, text)
            .line_height(ty.line_body)
            .class(class)
            .wrapping()
            .into()
    };
    let name = Label::new(theme, FontRole::Heading, ty.title_size.0, details.name)
        .line_height(ty.line_body)
        .class(details.rarity)
        .wrapping();
    let facts = details
        .facts
        .into_iter()
        .map(|fact| line(fact, TextClass::Dim));
    let rule = (!details.mods.is_empty()).then(|| {
        container(hairline(theme))
            .width(RULE_WIDTH)
            .padding([t.space.sm.0, 0.0])
    });
    let mods = details
        .mods
        .into_iter()
        .flat_map(|(text, class)| text.lines().map(move |text| (text, class)))
        .map(|(text, class)| line(text.to_owned(), class));
    let lines = column![name]
        .extend(facts)
        .push(rule)
        .extend(mods)
        .align_x(Alignment::Center);
    container(lines)
        .center_x(Length::Fill)
        .padding(t.space.lg.0)
        .class(ContainerClass::Sunken)
        .into()
}

/// The row below the last listing: fetches more, or says why it cannot
fn more<'a>(theme: &SiftTheme, text: String, class: TextClass) -> Element<'a, Message> {
    let t = theme.tokens();
    let label = Label::new(theme, FontRole::Body, t.typography.label_size.0, text).class(class);
    button(container(label).center(Length::Fill))
        .padding(0)
        .width(Length::Fill)
        .height(t.listing.row_height.0)
        .class(ButtonClass::Row { open: false })
        .on_press(Message::More)
        .into()
}
