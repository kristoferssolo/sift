//! The prices on a card: whether they are out of date, the listings and
//! when their ages change

use sift_core::price_check::{Failure, More, Prices, Reopened};
use sift_trade::Listing;

use crate::tabs::price::{card::Card, clock};

impl Card {
    /// Whether the prices belong to another search than the controls show
    pub(in crate::tabs::price) fn is_stale(&self) -> bool {
        self.unusable().is_some()
            || self.league != self.terms.league
            || !self.query.same_search(&self.searched)
    }

    /// What the past check showed, until a current estimate replaces it
    pub(in crate::tabs::price) fn earlier(&self) -> Option<&Reopened> {
        self.reopened.as_ref().filter(|_| self.estimate.is_none())
    }

    /// The priced listings, cheapest first
    pub(in crate::tabs::price) fn listings(&self) -> impl Iterator<Item = &Listing> {
        let results = match &self.prices {
            Prices::Listed(results) => results.listings.as_slice(),
            Prices::Unsearched | Prices::Loading | Prices::Failed(_) => &[],
        };
        results.iter().filter(|listing| listing.price.is_some())
    }

    /// Whether listings are left to fetch; out-of-date ones are not worth a
    /// request
    pub(in crate::tabs::price) fn more(&self) -> More {
        match &self.prices {
            _ if self.is_stale() => More::None,
            Prices::Listed(results) => results.more,
            Prices::Unsearched | Prices::Loading | Prices::Failed(_) => More::None,
        }
    }

    /// When a shown age or countdown next reads differently
    pub(in crate::tabs::price) fn next_tick(&self, now: u64) -> Option<u64> {
        let listed = self.listings().map(|listing| listing.listed.unix_seconds());
        let earlier = self.earlier().map(|earlier| earlier.at);
        let ages = clock::ages_change(listed.chain(earlier), now);
        let failure = match (&self.prices, self.more()) {
            (Prices::Failed(failure), _) => Some(*failure),
            (_, More::Failed(failure)) => Some(failure),
            _ => None,
        };
        let countdown = failure
            .and_then(Failure::retry_at)
            .and_then(|until| clock::wait_changes(until, now));
        ages.into_iter().chain(countdown).min()
    }
}
