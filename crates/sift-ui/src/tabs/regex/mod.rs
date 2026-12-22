//! The regex tab: mods to want or avoid, the search string that finds them
//! in the game's stash or map window, and saved presets
//!
//! The mod lists, strings and limits come from the core's regex service. The
//! tab asks for a string after every change and shows the previous one until
//! the answer arrives. Each tool of each game keeps its own selection.

mod board;
mod draft;
mod naming;
mod status;
mod view;

use sift_core::regex::RegexState;
use sift_game::Game;
use sift_regex::Tool;
use sift_widgets::Element;

pub use crate::tabs::regex::draft::Choice;
use crate::tabs::{Action, Context, TabModule, regex::board::Board};

/// What the user did in the tab while it showed `game`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub game: Game,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The view shows a tool whose mods are not loaded, or the user wants
    /// to try loading them again
    Load,
    SelectTool(Tool),
    /// Load the preset with this name, or start over without one
    SelectPreset(Option<String>),
    /// Delete the preset that shows
    DeletePreset,
    /// The text that filters the mod list, as typed
    Filter(String),
    /// Show only selected mods, or all again
    ToggleSelected,
    /// Show every mod again
    ShowAll,
    /// Remove everything from the selection
    Clear,
    /// Want or avoid the mod at this index of the tool's list, or stop
    Toggle(usize, Choice),
    /// The free text of the custom tool, as typed
    Text(String),
    /// Put the search string on the clipboard
    Copy,
    /// Ask for the name to save the selection under
    NamePreset,
    /// That name, as typed
    Name(String),
    SavePreset,
    /// Close the name field
    CancelName,
}

/// Both games' boards, kept while another tab or game shows
#[derive(Debug)]
pub struct State {
    poe1: Board,
    poe2: Board,
}

impl Default for State {
    fn default() -> Self {
        Self {
            poe1: Board::new(Game::Poe1),
            poe2: Board::new(Game::Poe2),
        }
    }
}

impl State {
    /// Take the newest state from the core; returns whether anything changed
    ///
    /// An answer to an older selection is left out.
    pub fn take(&mut self, state: &RegexState) -> bool {
        let poe1 = self.poe1.take(state);
        let poe2 = self.poe2.take(state);
        poe1 || poe2
    }

    const fn board(&self, game: Game) -> &Board {
        match game {
            Game::Poe1 => &self.poe1,
            Game::Poe2 => &self.poe2,
        }
    }
}

impl TabModule for State {
    type Message = Message;

    fn update(&mut self, Message { game, event }: Message) -> Option<Action> {
        match game {
            Game::Poe1 => self.poe1.update(event),
            Game::Poe2 => self.poe2.update(event),
        }
    }

    fn view(&self, context: Context) -> Element<'_, Message> {
        let game = context.theme.game();
        view::board(self.board(game), context.theme).map(move |event| Message { game, event })
    }
}
