//! The card's widgets, laid out as the price section of the tabbed layout
//! mock
//!
//! Each part is its own component, so another layout can place the header,
//! the mod list or the listings elsewhere.

mod header;
mod item;
mod listings;
mod meta;
mod mods;

use iced::{
    Length,
    widget::{column, responsive},
};
use sift_widgets::{
    Element,
    theme::SiftTheme,
    widget::{hairline, panel},
};

use crate::card::{
    Card, CardMessage,
    metrics::Metrics,
    view::{header::header, item::item, listings::listings, meta::meta, mods::mods},
};

impl Card {
    /// The card, as wide as its container and as tall as its content
    ///
    /// The container sets the width; a narrow one selects the compact
    /// metrics.
    #[must_use]
    pub fn view(&self) -> Element<'_, CardMessage> {
        let theme = SiftTheme::new(self.game);
        responsive(move |size| self.layout(&theme, Metrics::new(theme.tokens(), size.width)))
            .height(Length::Shrink)
            .into()
    }

    fn layout(&self, theme: &SiftTheme, metrics: Metrics) -> Element<'_, CardMessage> {
        let included = self.query.stats.iter().map(|stat| stat.enabled);
        let body = column![
            mods(theme, metrics, included.zip(&self.mods)),
            meta(theme, &self.prices, &self.league.0),
            listings(theme, &self.prices),
        ]
        .padding([theme.tokens().space.md.0, metrics.pad_x]);
        panel(
            theme,
            column![
                header(theme, metrics, self.game),
                hairline(theme),
                item(theme, metrics, self),
                hairline(theme),
                body,
            ],
        )
        .padding(0)
        .width(Length::Fill)
        .into()
    }
}
