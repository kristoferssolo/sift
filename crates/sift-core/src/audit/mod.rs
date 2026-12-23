//! The economy audit: which items of the open filter sit in a tier that no
//! longer fits their price
//!
//! [`AuditService::serve`] works only for the game whose audit shows. It
//! compares the filter editor's current version with the prices of the
//! league and publishes an [`AuditState`]. It compares again when either
//! changes, never otherwise, on the runtime's blocking threads.
//!
//! Applying goes through the filter editor as one undo step in memory. The
//! file changes only when the user saves, as for every other edit.

mod compare;
mod desk;
mod evidence;
mod ladder;
mod limits;
mod plan;
mod service;

use std::sync::Arc;

use sift_game::Game;
use sift_pricing::Credit;

pub use crate::audit::{
    compare::AuditPrices,
    plan::{Category, Change, Direction, Hides, TierLimit, unit},
    service::AuditService,
};
use crate::{PerGame, filter_editor::TierMoves, settings::Currency};

/// The audit of each game
pub type AuditState = PerGame<GameAudit>;

/// One game's audit as the view shows it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameAudit {
    pub status: Status,
    /// The currency the user wants prices in; those of less than one
    /// [`Audit::divine`] stay in the game's [`unit()`]
    pub currency: Currency,
    /// What the newest request led to
    pub notice: Option<Notice>,
    /// The moves [`Request::Undo`] takes back; `None` when the filter's
    /// latest edit was no audit
    pub undo: Option<TierMoves>,
    /// Counts the answered requests, so that a view knows when its own is
    pub answered: u64,
    /// The filter changed, the prices ran out or moves are on their way to
    /// the filter, and the outcome is not here yet
    pub busy: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// No filter is open
    #[default]
    NoFilter,
    /// The prices are on their way or being compared
    Loading,
    /// No prices are to be had
    Failed,
    /// The user's league ended, so nothing has a price there
    LeagueEnded,
    /// The newest prices are too old to go by; they are from this Unix
    /// second
    Stale(u64),
    Ready(Arc<Audit>),
}

/// One version of a filter compared with one set of prices
#[derive(Clone, Debug, PartialEq)]
pub struct Audit {
    pub categories: Vec<Category>,
    /// What a divine orb costs, in the game's [`unit()`]
    pub divine: Option<f64>,
    /// Unix second the prices are from
    pub fetched_at: u64,
    /// The credit to show with the prices
    pub credit: Credit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// This many items changed tiers
    Applied(usize),
    /// This many items are back in their old tiers
    Restored(usize),
    /// The filter or the prices changed first, so nothing was applied
    Outdated,
}

/// What the user asks of the audit
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Ask for the prices again
    Retry(Game),
    /// Move the ticked items of one category, all of them or none, if the
    /// filter and the prices are still the same
    Apply {
        game: Game,
        /// The audit the user saw
        audit: Arc<Audit>,
        kind: String,
        bases: Vec<String>,
    },
    /// Take the latest moves back
    Undo(Game),
}
