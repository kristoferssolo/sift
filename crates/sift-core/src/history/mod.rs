//! The history: recent price checks kept in `state.db`, to open again
//!
//! The [`PriceChecker`](crate::price_check::PriceChecker) tells a
//! [`Recorder`] about each check and the price it shows, without waiting.
//! [`HistoryService`] stores them, publishes both games' lists and hands an
//! item the user opens back to the checker, which shows it without a
//! request.
//!
//! - Each check of a copied item is one row. Its price is the one the card
//!   leads with, and its time is when that price arrived. Without a price the
//!   row says so.
//! - A new search replaces the price once it finds one. In another league
//!   than before it gets a row of its own.
//! - An item checked again replaces its older rows once it has a price.
//! - Opening an item records nothing until a search from there finds a
//!   price.
//! - The newest [`LIMIT`] checks of each game stay.

mod recorder;
mod service;
mod stored;

use std::sync::Arc;

use sift_game::{Game, LeagueId};
use tokio::sync::{mpsc, watch};

pub use crate::history::{
    recorder::{Events, Recorder, recorder},
    service::HistoryService,
};
use crate::price_check::{CheckId, ItemText, PriceCheck, ShownPrice};

/// How many checks of each game are kept
pub const LIMIT: u32 = 500;

/// Identifies one recorded check; no other ever gets the same
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryId(pub i64);

/// What a view asks of the service
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Read the lists again, which also follows a changed time zone
    Refresh,
    /// Show the item of a check in the price check tab
    Open {
        entry: EntryId,
        /// The check the user sees now; a newer one of a copied item stays
        over: Option<CheckId>,
    },
}

/// Everything views show about past checks
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryState {
    poe1: Checks,
    poe2: Checks,
    /// Seconds to add to the current Unix time for the local wall clock
    pub utc_offset: i64,
    /// The newest price check and its place in the list, if it has one
    pub current: Option<(CheckId, EntryId)>,
    /// What went wrong last, until something of its kind works again
    pub problem: Option<Problem>,
}

/// One game's checks
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Checks {
    #[default]
    Loading,
    /// Newest first
    Ready(Arc<[PastCheck]>),
    /// The database could not be read
    Failed,
}

/// One recorded check as a list shows it
#[derive(Clone, Debug, PartialEq)]
pub struct PastCheck {
    pub id: EntryId,
    pub name: String,
    /// The base type, or the item class of an item that has none
    pub base: Option<String>,
    /// `None` when the check showed no price
    pub price: Option<ShownPrice>,
    /// In Unix seconds
    pub at: u64,
    /// Seconds to add to `at` for the local wall clock at that time
    pub utc_offset: i64,
    /// This version cannot read the item's text, so it does not open
    pub unreadable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The newest check is not in the list
    NotSaved,
    NotOpened,
}

impl HistoryState {
    #[must_use]
    pub const fn checks(&self, game: Game) -> &Checks {
        match game {
            Game::Poe1 => &self.poe1,
            Game::Poe2 => &self.poe2,
        }
    }

    /// Replace the checks of one game
    pub fn set_checks(&mut self, game: Game, checks: Checks) {
        match game {
            Game::Poe1 => self.poe1 = checks,
            Game::Poe2 => self.poe2 = checks,
        }
    }

    /// Mark the lists that were never read as failed
    fn fail_unread(&mut self) {
        for checks in [&mut self.poe1, &mut self.poe2] {
            if *checks == Checks::Loading {
                *checks = Checks::Failed;
            }
        }
    }
}

/// Something that happened to the newest price check
#[derive(Clone, Debug)]
pub(crate) enum Event {
    Checked {
        check: CheckId,
        item: Box<CheckedItem>,
        /// Its place in the list, for an item opened from there
        entry: Option<EntryId>,
    },
    Priced {
        check: CheckId,
        /// The league the price is from, which a new search can change
        league: LeagueId,
        price: ShownPrice,
        at: u64,
    },
    /// This version cannot parse the item of this check
    Unreadable(EntryId),
    /// There is no price checker for the item's game
    NotReopened,
}

/// What the history keeps of a checked item
#[derive(Clone, Debug)]
pub(crate) struct CheckedItem {
    game: Game,
    league: LeagueId,
    name: String,
    base: Option<String>,
    text: ItemText,
    at: u64,
}

impl Event {
    /// `check` started `at` this time
    pub(crate) fn checked(check: &PriceCheck, entry: Option<EntryId>, at: u64) -> Self {
        let item = &check.card.item;
        Self::Checked {
            check: check.id,
            item: Box::new(CheckedItem {
                game: item.game(),
                league: check.league.clone(),
                name: item.name().to_owned(),
                base: item.base().or_else(|| item.class()).map(str::to_owned),
                text: check.card.text.clone(),
                at,
            }),
            entry,
        }
    }
}

/// Pass `request` on to the service without waiting; if that fails, `state`
/// says so, so that no view waits for it
pub(crate) fn forward(
    service: Option<&mpsc::Sender<Request>>,
    state: &watch::Sender<HistoryState>,
    request: Request,
) {
    let sent = service.is_some_and(|service| service.try_send(request).is_ok());
    if sent {
        return;
    }
    tracing::warn!("the history service is busy or missing");
    state.send_modify(|state| match request {
        Request::Refresh => state.fail_unread(),
        Request::Open { .. } => state.problem = Some(Problem::NotOpened),
    });
}
