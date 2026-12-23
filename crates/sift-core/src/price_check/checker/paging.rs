//! The pages of the newest search

use std::ops::Range;

use sift_game::Game;
use sift_net::{HttpTransport, TradeError};
use sift_trade::{FETCH_LIMIT, FetchResult, SearchResult};

use crate::{
    price_check::{
        More, PriceBooks, Prices, Results, SearchId, ShownPrice,
        checker::{PriceChecker, Started},
    },
    pricing::WallClock,
};

/// The newest search and how far its listings are fetched
pub(super) struct Page {
    pub(super) search: SearchId,
    pub(super) game: Game,
    pub(super) found: SearchResult,
    /// Index of the first listing not fetched yet
    pub(super) next: usize,
}

impl Page {
    /// The listings the next fetch asks for; empty after the last page
    fn range(&self) -> Range<usize> {
        let end = self
            .next
            .saturating_add(FETCH_LIMIT)
            .min(self.found.ids.len());
        self.next..end
    }

    pub(super) fn more(&self) -> More {
        if self.range().is_empty() {
            More::None
        } else {
            More::Available
        }
    }
}

impl<T: HttpTransport, W: WallClock, B: PriceBooks> PriceChecker<T, W, B> {
    /// Remember `page` unless a newer search has started
    pub(super) fn keep(&self, page: Page) {
        let mut kept = self.page();
        if self.is_newest(page.search) {
            *kept = Some(page);
        }
    }

    /// Fetch the next page of `search`; `None` when it is not the newest
    /// search, has no more listings or is already fetching them
    pub(super) fn more(&self, search: SearchId) -> Option<Started<'_>> {
        let page = self.page();
        let current = page.as_ref().filter(|page| page.search == search)?;
        let range = current.range();
        let engine = self.engine(current.game)?;
        if range.is_empty() || !self.set_more(search, More::Loading) {
            return None;
        }
        let end = range.end;
        let request = engine.client.fetch(&current.found, range);
        drop(page);
        let listings = async move {
            let fetched = request.await;
            self.finish_more(search, end, fetched);
        };
        Some(Started {
            listings: Box::pin(listings),
            unpriced: None,
        })
    }

    fn finish_more(&self, search: SearchId, end: usize, fetched: Result<FetchResult, TradeError>) {
        match fetched {
            Ok(fetched) => {
                let Some(more) = self.advance(search, end) else {
                    return;
                };
                self.update_results(search, |results| {
                    results.listings.extend(fetched.listings);
                    results.more = more;
                    true
                });
            }
            Err(error) => {
                self.set_more(search, More::Failed(self.failure(&error)));
            }
        }
    }

    /// Move `search` on to the listing at `next`; `None` when a newer search
    /// replaced it
    fn advance(&self, search: SearchId, next: usize) -> Option<More> {
        let mut page = self.page();
        let current = page.as_mut().filter(|page| page.search == search);
        let more = current.map(|current| {
            current.next = next;
            current.more()
        });
        drop(page);
        more
    }

    /// Publish `more` for `search`; returns whether it changed
    fn set_more(&self, search: SearchId, more: More) -> bool {
        self.update_results(search, |results| {
            let changed = results.more != more;
            results.more = more;
            changed
        })
    }

    fn update_results(&self, search: SearchId, change: impl FnOnce(&mut Results) -> bool) -> bool {
        self.update(|check| {
            let unpriced = ShownPrice::of(check).is_none();
            let changed = match &mut check.prices {
                Prices::Listed(results) if check.search == search => change(results),
                _ => false,
            };
            // The first page can have only listings without a price
            if changed && unpriced {
                self.record_price(check);
            }
            changed
        })
    }
}
