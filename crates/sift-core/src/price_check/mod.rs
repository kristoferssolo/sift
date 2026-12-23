//! Price checks: from clipboard text to an item card, then its listings
//!
//! [`PriceChecker::check`] runs the core loop after the copy. It parses the
//! item, matches its stats, builds the trade query and asks the loot filter
//! for a verdict, then publishes the card at once, so the UI renders it
//! before any request. One trade search and one fetch follow, and their
//! listings or failure replace the loading state. A price estimate joins the
//! card on its own once the price data is there. A newer check replaces the
//! card and cancels the older check's requests.
//!
//! [`PriceChecker::serve`] takes the card's own requests: another search
//! with an edited query, or the next page of listings. It also reopens items
//! from the [history](crate::history), which sends nothing: such a card has
//! no listings until the user searches from it.
//!
//! League, sellers and currency come from the
//! [settings](crate::settings). A change there marks the shown prices as out
//! of date and changes the currency of the estimate, but it never starts a
//! search.
//!
//! The state goes out on a `watch` channel: views always see the newest
//! check and never a queue of stale ones. Every check takes an explicit
//! [`Game`].

mod checker;
mod estimate;
mod failure;
mod prepare;
mod shown;
mod terms;

use std::sync::Arc;

use sift_game::{Game, LeagueId};
use sift_trade::{Listing, TradeQuery};
use thiserror::Error;

pub use crate::price_check::{
    checker::PriceChecker,
    estimate::{Estimate, PriceBooks},
    failure::Failure,
    prepare::{GameData, ItemCard, ItemText, PrepareError},
    shown::{Reopen, Reopened, ShownPrice},
    terms::SearchTerms,
};

/// Identifies one price check, so a view can tell a new card from new prices
/// for the card it shows
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CheckId(pub u64);

/// Identifies one trade search; a check starts with one and gets another
/// each time the user searches again
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SearchId(pub u64);

/// The newest price check, as views see it
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PriceCheckState {
    /// No check has run yet
    #[default]
    Idle,
    Active(Arc<PriceCheck>),
}

/// One price check: the card and what is known about its prices
#[derive(Clone, Debug, PartialEq)]
pub struct PriceCheck {
    pub id: CheckId,
    /// The league the shown prices are from
    pub league: LeagueId,
    /// Where the next search looks, which follows the settings
    pub terms: SearchTerms,
    pub card: ItemCard,
    /// What the item usually sells for; `None` until the price data arrives
    /// and for items it does not cover
    pub estimate: Option<Estimate>,
    /// The search `prices` belong to
    pub search: SearchId,
    /// What that search asked for, so a view can tell when its own query has
    /// moved on and the prices are out of date
    pub searched: TradeQuery,
    pub prices: Prices,
    /// The earlier check this one shows again; `None` for an item copied
    /// just now
    pub reopened: Option<Reopened>,
}

/// The prices of a check
#[derive(Clone, Debug, PartialEq)]
pub enum Prices {
    /// Nothing was asked for yet: the item was reopened from the history
    Unsearched,
    /// The search or fetch is in flight
    Loading,
    Listed(Results),
    Failed(Failure),
}

/// A search's match count and the cheapest listings fetched so far
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    /// Listings that matched
    pub total: u64,
    /// The total is an estimate
    pub inexact: bool,
    /// Fetched listings in price order; sold and unreadable ones are left
    /// out
    pub listings: Vec<Listing>,
    pub more: More,
}

/// Whether a search has listings that are not fetched yet
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum More {
    /// Every listing the search returned is fetched
    None,
    Available,
    /// The next page is in flight
    Loading,
    /// The last page failed; asking again tries it once more
    Failed(Failure),
}

/// What the card asks of the price checker, one request per user action
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Search again with an edited query of this check; does nothing while
    /// the same search is still in flight
    Search { check: CheckId, query: TradeQuery },
    /// Fetch the next page of listings of this search
    More(SearchId),
    /// Show an item from the history again, without a request
    Reopen(Reopen),
}

/// Why a check produced no card
#[derive(Debug, Error)]
pub enum CheckError {
    #[error("no price check data for {0}")]
    Unsupported(Game),
    #[error(transparent)]
    Prepare(#[from] PrepareError),
}
