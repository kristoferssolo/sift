//! What the audit service knows about one game

use std::sync::Arc;

use sift_filter::{BaseTypes, Document};

use crate::{
    audit::{Notice, Status, compare::Known},
    filter_editor::TierChange,
    settings::GamePreferences,
};

/// One game's audit
#[derive(Default)]
pub(super) struct Desk {
    /// The league and currency in use
    pub(super) chosen: Arc<GamePreferences>,
    pub(super) bases: Option<Arc<BaseTypes>>,
    pub(super) status: Status,
    /// What a [`Status::Ready`] was made from
    pub(super) known: Option<Known>,
    /// Moves that wait until the prices turn out to be the same
    pub(super) wish: Option<Wish>,
    /// The request the filter editor has not answered yet
    pub(super) asked: Option<Asked>,
    pub(super) told: Option<Told>,
    pub(super) answered: u64,
    pub(super) busy: bool,
    /// How often in a row the prices were stale
    pub(super) polls: u64,
}

/// What the newest request led to
pub(super) struct Told {
    pub(super) notice: Notice,
    /// The version of the filter it was open with; an edit after that makes
    /// the notice old news
    pub(super) of: Option<Arc<Document>>,
}

/// A change for the filter editor
pub(super) struct Wish {
    /// The version it is for
    pub(super) of: Arc<Document>,
    pub(super) change: TierChange,
    /// What to tell once it is done
    pub(super) done: Notice,
}

#[derive(Clone, Copy)]
pub(super) struct Asked {
    pub(super) id: u64,
    /// What to tell once it is done
    pub(super) done: Notice,
}

impl Desk {
    /// Use the league and currency of `chosen`; whether the league is another
    /// one or ended
    ///
    /// Prices of the former league must not move anything any more.
    pub(super) fn follow(&mut self, chosen: Arc<GamePreferences>) -> bool {
        let moved = !self.is_for_league_of(&chosen);
        self.chosen = chosen;
        if moved {
            self.known = None;
            self.polls = 0;
            if self.status != Status::NoFilter {
                self.status = Status::Loading;
            }
        }
        moved
    }

    /// Whether the league of `chosen` is the one this desk is about
    pub(super) fn is_for_league_of(&self, chosen: &GamePreferences) -> bool {
        self.chosen.league == chosen.league && self.chosen.league_ended == chosen.league_ended
    }

    pub(super) fn answer(&mut self, notice: Notice, of: Option<Arc<Document>>) {
        self.told = Some(Told { notice, of });
        self.answered = self.answered.saturating_add(1);
    }
}
