//! Search strings: the mods each tool can search for, the string for the
//! newest selection, and saved presets
//!
//! [`RegexService`] prepares the engine of a tool when a view first needs
//! it and keeps it. Engines and searches run on blocking threads, so
//! neither the UI nor other services wait for them. Each tool searches for
//! its newest selection only: one that arrives during a search waits, and
//! replaces any other that waits.
//!
//! The state goes out on a `watch` channel. Every answer carries the
//! [`QueryId`] it belongs to, so a view can tell an old one from the one it
//! waits for.

mod presets;
mod queue;
mod service;

use std::{fmt, sync::Arc};

use sift_game::Game;
use sift_regex::{Answer, Engine, Error, Preset, Tool};

pub use crate::regex::{
    presets::{Change, ChangeId, Outcome, Presets, SavedPreset},
    queue::{Inbox, Requests, requests},
    service::RegexService,
};

/// One tool of one game
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToolId {
    pub game: Game,
    pub tool: Tool,
}

/// Identifies one selection a view asked a string for; newer ones are greater
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct QueryId(pub u64);

/// What a view asks of the service
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Load the mods of a tool and the presets of its game, unless they are
    /// loaded; tries again after a failure
    Open(ToolId),
    /// Build the string for a selection
    Search {
        of: ToolId,
        id: QueryId,
        request: sift_regex::Request,
    },
    /// Save a preset under its name
    Save {
        id: ChangeId,
        preset: Preset,
        /// Whether it may replace the preset of that name
        overwrite: bool,
    },
    /// Delete the preset with this name
    Delete {
        id: ChangeId,
        game: Game,
        name: String,
    },
}

/// Everything views show about search strings
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegexState {
    tools: Vec<(ToolId, ToolState)>,
    presets: Vec<(Game, Presets)>,
}

impl RegexState {
    /// A tool's mods and answer; `None` until something asks for them
    #[must_use]
    pub fn tool(&self, id: ToolId) -> Option<&ToolState> {
        let (_, state) = self.tools.iter().find(|(tool, _)| *tool == id)?;
        Some(state)
    }

    /// A game's presets; `None` until something asks for them
    #[must_use]
    pub fn presets(&self, game: Game) -> Option<&Presets> {
        let (_, presets) = self.presets.iter().find(|(of, _)| *of == game)?;
        Some(presets)
    }

    /// Replace the state of one tool
    pub fn set_tool(&mut self, id: ToolId, state: ToolState) {
        self.tools.retain(|(tool, _)| *tool != id);
        self.tools.push((id, state));
    }

    /// Replace the presets of one game
    pub fn set_presets(&mut self, game: Game, presets: Presets) {
        self.presets.retain(|(of, _)| *of != game);
        self.presets.push((game, presets));
    }
}

impl RegexState {
    /// Show that the service never got `request`, so that no view waits for
    /// it
    pub(crate) fn refuse(&mut self, request: &Request) {
        let (game, id) = match request {
            Request::Open(of) => {
                if self.tool(*of).is_none() {
                    let mods = Mods::Failed;
                    self.set_tool(*of, ToolState { mods, answer: None });
                }
                return;
            }
            Request::Search { .. } => return,
            Request::Save { id, preset, .. } => (preset.game, *id),
            Request::Delete { id, game, .. } => (*game, *id),
        };
        let outcome = Outcome::Failed;
        let mut presets = self.presets(game).cloned().unwrap_or_default();
        presets.last = Some(Change { id, outcome });
        self.set_presets(game, presets);
    }
}

/// One tool's mods and the newest string built from them
#[derive(Clone, Debug, PartialEq)]
pub struct ToolState {
    pub mods: Mods,
    pub answer: Option<Answered>,
}

/// The mods a tool can search for
#[derive(Clone, Debug, PartialEq)]
pub enum Mods {
    Loading,
    Ready(SharedEngine),
    /// The game data has no usable mods for this tool
    Failed,
}

/// The string for one selection, or why there is none
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub id: QueryId,
    pub result: Result<Answer, Error>,
}

/// An engine that views read the mods of; equal only to itself
#[derive(Clone)]
pub struct SharedEngine(Arc<Engine>);

impl From<Engine> for SharedEngine {
    fn from(engine: Engine) -> Self {
        Self(Arc::new(engine))
    }
}

impl SharedEngine {
    #[must_use]
    pub fn engine(&self) -> &Engine {
        &self.0
    }
}

impl PartialEq for SharedEngine {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for SharedEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedEngine")
            .field("game", &self.0.game())
            .field("tool", &self.0.tool())
            .finish_non_exhaustive()
    }
}
