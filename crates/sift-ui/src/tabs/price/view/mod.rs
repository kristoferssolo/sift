//! The price tab's widgets, laid out as in the tabbed layout mock

mod controls;
mod item;
mod listings;
mod meta;
mod mods;
mod reveal;

use iced::{
    Length, Padding, Size,
    widget::{
        column, container, keyed_column,
        scrollable::{Direction, Scrollable, Scrollbar},
    },
};
use sift_widgets::{
    Element,
    theme::SiftTheme,
    widget::{Fill, FocusWalk, hairline},
};

pub use crate::tabs::price::view::reveal::reveal;
use crate::tabs::price::{
    Message,
    card::Card,
    metrics::Metrics,
    view::{
        controls::{actions, chip_row},
        item::item,
        listings::listings,
        meta::meta,
        mods::mods,
    },
};

/// The card in a tab of `size`
///
/// The listings scroll in the height the parts above leave. In a window too
/// low for that, the whole tab scrolls as well.
pub(super) fn card<'a>(
    card: &'a Card,
    theme: &SiftTheme,
    now: u64,
    size: Size,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let metrics = Metrics::new(t, size.width);
    let controls = column![
        chip_row(theme, card),
        mods(theme, metrics, card),
        actions(theme, card.unusable().is_none()),
        meta(theme, card),
        hairline(theme),
    ]
    .spacing(t.space.md.0)
    .padding(Padding::from([0.0, metrics.pad_x]).top(t.space.md.0));
    let top = column![item(theme, metrics, card), hairline(theme), controls];
    // Keyed, so a new search starts scrolled to the top. The column keeps the
    // widget under the key the same when a notice replaces the rows, which a
    // keyed column relies on without a check
    let listings = column![listings(theme, metrics, card, now)];
    let listings = keyed_column([(card.search, listings.into())]).height(Length::Fill);
    let listings = container(listings)
        .height(Length::Fill)
        .padding(Padding::from([0.0, metrics.pad_x]).bottom(t.space.md.0));
    let content = Fill::new(top, listings, size.height, t.listing.min_height.0);
    // Around the scrollable, so a mod reached by key scrolls into view
    FocusWalk::new(scroll(theme, content), Message::Search).into()
}

/// `content` behind a thin vertical scrollbar
fn scroll<'a>(
    theme: &SiftTheme,
    content: impl Into<Element<'a, Message>>,
) -> Scrollable<'a, Message, SiftTheme> {
    let width = theme.tokens().space.sm.0;
    let bar = Scrollbar::new().width(width).scroller_width(width);
    Scrollable::with_direction(content, Direction::Vertical(bar)).height(Length::Fill)
}
