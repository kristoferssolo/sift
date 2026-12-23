//! What the item of a check usually sells for

use sift_game::LeagueId;
use sift_item::Item;
use sift_net::HttpTransport;

use crate::{
    price_check::{CheckId, Estimate, PriceBooks, checker::PriceChecker},
    pricing::WallClock,
};

/// A check without an estimate, and where to look for one
pub(super) struct Unpriced {
    pub(super) check: CheckId,
    pub(super) item: Item,
    pub(super) league: LeagueId,
}

impl<T: HttpTransport, W: WallClock, B: PriceBooks> PriceChecker<T, W, B> {
    /// Look up what the item usually sells for and publish it, unless the
    /// check has an estimate by then
    pub(super) async fn estimate(&self, unpriced: Unpriced) {
        let Unpriced {
            check: id,
            item,
            league,
        } = unpriced;
        if let Some(book) = self.books.price_book(item.game(), &league).await
            && let Some(mut estimate) = Estimate::of(&item, &book)
        {
            self.update(|check| {
                let newest = check.id == id && check.league == league && check.estimate.is_none();
                if newest {
                    estimate.currency = self.chosen(item.game()).currency;
                    check.estimate = Some(estimate);
                    self.record_price(check);
                }
                newest
            });
        }
    }
}
