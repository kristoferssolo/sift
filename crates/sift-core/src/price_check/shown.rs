//! The price a check showed, and checks shown again later

use sift_game::{Game, LeagueId};

use crate::{
    history::EntryId,
    price_check::{CheckId, ItemText, PriceCheck, Prices},
};

/// The price a card leads with: the estimate, or else the cheapest listing
#[derive(Clone, Debug, PartialEq)]
pub struct ShownPrice {
    pub amount: f64,
    /// The name of an estimate's currency, such as `Chaos Orb`, or the trade
    /// id of a listing's, such as `chaos`
    pub currency: String,
    /// What the item usually sells for, rather than what a listing asks
    pub estimated: bool,
}

impl ShownPrice {
    /// `None` while `check` shows no price
    pub(super) fn of(check: &PriceCheck) -> Option<Self> {
        if let Some(estimate) = &check.estimate {
            return Some(Self {
                amount: estimate.price().amount,
                currency: estimate.price().currency.as_str().to_owned(),
                estimated: true,
            });
        }
        let Prices::Listed(results) = &check.prices else {
            return None;
        };
        let mut priced = results.listings.iter().filter_map(|it| it.price.as_ref());
        priced.next().map(|cheapest| Self {
            amount: cheapest.amount,
            currency: cheapest.currency.clone(),
            estimated: false,
        })
    }
}

/// What an earlier check of a reopened item showed
#[derive(Clone, Debug, PartialEq)]
pub struct Reopened {
    /// Its price, which may no longer be right
    pub price: Option<ShownPrice>,
    /// When that was, in Unix seconds
    pub at: u64,
}

/// An item to show again
#[derive(Clone, Debug, PartialEq)]
pub struct Reopen {
    /// Its place in the history
    pub entry: EntryId,
    pub game: Game,
    pub league: LeagueId,
    pub text: ItemText,
    pub earlier: Reopened,
    /// The check that showed when the user asked; an item copied since then
    /// stays
    pub over: Option<CheckId>,
}
