//! The filter editor: one loot filter per game, edited in memory and saved
//! on request
//!
//! [`FilterEditor::serve`] follows the newest price check and shows the rule
//! that decides about its item. Views send [`FilterRequest`]s and draw the
//! [`FilterView`]s that come back on a `watch` channel. Edits stay in memory,
//! whatever item comes next, until a save goes through `sift-store`'s
//! conflict check and checkpoints. All parsing and file work runs on the
//! runtime's blocking threads.
//!
//! A saved filter reaches the price checker through the [`SavedFilter`] both
//! share, and the verdict of the shown price check follows at once.
//!
//! Which file is open follows the [settings](crate::settings). While the
//! open one has unsaved edits, another one waits until they are saved or
//! taken back.

mod desk;
mod queue;
mod rule;
mod saved;
mod service;
mod session;

use std::{sync::Arc, time::SystemTime};

use sift_filter::{BaseMove, Document, Edit, EditError};
use sift_game::Game;

use crate::PerGame;

pub use crate::filter_editor::{
    queue::{Inbox, Requests, requests},
    rule::{BaseChoice, ConditionView, Fit, RuleView, TierChoice},
    saved::SavedFilter,
    service::FilterEditor,
    session::FilterSession,
};

/// The editor of each game that has a filter
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterState {
    poe1: Option<Arc<FilterView>>,
    poe2: Option<Arc<FilterView>>,
}

impl FilterState {
    /// `None` while no filter is set for `game`
    #[must_use]
    pub const fn get(&self, game: Game) -> Option<&Arc<FilterView>> {
        match game {
            Game::Poe1 => self.poe1.as_ref(),
            Game::Poe2 => self.poe2.as_ref(),
        }
    }

    /// Show `view` for `game`, or no filter; returns whether that changed
    /// anything
    pub fn set(&mut self, game: Game, view: Option<FilterView>) -> bool {
        let slot = match game {
            Game::Poe1 => &mut self.poe1,
            Game::Poe2 => &mut self.poe2,
        };
        let changed = slot.as_deref() != view.as_ref();
        if changed {
            *slot = view.map(Arc::new);
        }
        changed
    }
}

/// One game's filter as the view shows it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterView {
    /// File name without its folder
    pub file: String,
    /// Whether edits wait to be saved
    pub modified: bool,
    pub wanted: Wanted,
    pub can_undo: bool,
    pub can_redo: bool,
    /// When each version that can be restored was replaced, newest first
    pub backups: Vec<SystemTime>,
    pub notice: Option<Notice>,
    pub focus: Focus,
}

/// Which filter the settings name
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wanted {
    #[default]
    Open,
    /// Another one, which opens once the edits of this one are saved or
    /// taken back
    Other,
}

/// What the editor is about
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Focus {
    /// The file could not be loaded; [`FilterAction::Reload`] tries again
    Unreadable(Unreadable),
    /// No item of this game was checked yet
    NoItem,
    /// No rule matches the item, so the game shows it its default way
    Unmatched,
    /// Another file decides, which Sift does not read
    Import {
        line: usize,
        file: Option<String>,
    },
    Rule(Arc<RuleView>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    Missing,
    /// The file is not UTF-8 text
    NotText,
    /// The system refused to read it
    Refused,
}

/// Why the last request did not do what it asked; the edits are all there
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Refused {
        edit: Edit,
        error: EditError,
    },
    /// Another program changed the file since it was loaded
    Changed {
        /// The request was a save, which [`FilterAction::Overwrite`] can
        /// force
        saving: bool,
    },
    /// The file is no longer there
    Missing,
    WriteProtected,
    SaveFailed,
    ReloadFailed(Unreadable),
    RestoreFailed,
}

/// What the user asks of one game's filter
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterRequest {
    pub game: Game,
    pub action: FilterAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterAction {
    Edit {
        edit: Edit,
        /// Edits of one drag share a number and make one undo step
        drag: Option<u32>,
    },
    Undo,
    Redo,
    /// Show the rule that decides about the item again
    ShowItemRule,
    /// Write the edits to the file, unless it changed on disk
    Save,
    /// Write the edits over what another program wrote, which stays as a
    /// backup
    Overwrite,
    /// Load the file again and drop the edits
    Reload,
    /// Put the version replaced at this time back in the file and drop the
    /// edits
    Restore(SystemTime),
    /// Take the notice away
    Dismiss,
    /// What the economy audit asks; answered in [`OpenFilter::answer`]
    Tiers(TierRequest),
}

/// Base types to move between the tiers of one `$type`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierMoves {
    pub kind: String,
    pub moves: Vec<BaseMove>,
}

/// A change of tiers for one version of a filter
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierRequest {
    /// Names the request in its answer
    pub id: u64,
    /// The version it was made for; for any other, nothing happens
    pub of: Arc<Document>,
    pub change: TierChange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TierChange {
    /// Make every move in one undo step, or none
    Move(TierMoves),
    /// Take the latest edit back, if it was a [`TierChange::Move`]
    Undo,
}

/// The filters being edited, for services that read them whole
pub type OpenFilters = PerGame<Option<OpenFilter>>;

/// One game's filter with every edit so far
#[derive(Clone, Debug)]
pub struct OpenFilter {
    /// A new pointer for each version
    pub document: Arc<Document>,
    /// The moves that [`TierChange::Undo`] would take back
    pub undo: Option<TierMoves>,
    /// The newest [`TierRequest`] and whether it was done
    pub answer: Option<(u64, bool)>,
}

impl FilterRequest {
    /// Whether `next` makes this request pointless: a later value of the
    /// same drag
    fn is_replaced_by(&self, next: &Self) -> bool {
        let drag = |request: &Self| match request.action {
            FilterAction::Edit { drag, .. } => drag,
            _ => None,
        };
        self.game == next.game && drag(self).is_some() && drag(self) == drag(next)
    }
}
