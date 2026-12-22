//! The regex tab with a core that answers when told to

use std::collections::HashMap;

use sift_core::{
    Command,
    regex::{
        Answered, Change, Mods, Outcome, Presets, QueryId, RegexState, Request, SavedPreset,
        SharedEngine, ToolId, ToolState,
    },
};
use sift_data::baseline;
use sift_game::Game;
use sift_regex::{Engine, Preset, Tool};
use sift_ui::{
    Effect, Message, Ui,
    tabs::{
        Message as TabMessage, Tab,
        regex::{Event, Message as RegexMessage},
    },
};

use crate::common::{NOW, active, check, listed};

/// Each game with the tool it opens on
pub const MAIN_TOOLS: [(Game, Tool); 2] = [(Game::Poe1, Tool::Maps), (Game::Poe2, Tool::Waystones)];

/// The window on the regex tab, with a core that answers when told to
pub struct Tester {
    pub ui: Ui,
    pub game: Game,
    state: RegexState,
    engines: HashMap<ToolId, SharedEngine>,
    pub presets: Vec<SavedPreset>,
    /// Searches the tab asked for, oldest first
    pub asked: Vec<(ToolId, QueryId, sift_regex::Request)>,
}

impl Tester {
    #[must_use]
    pub fn new(game: Game) -> Self {
        let mut ui = Ui::new(game, NOW);
        ui.price_check(&active(check(1, game, listed())), NOW);
        ui.update(Message::Open(Tab::Regex), NOW);
        let mut tester = Self {
            ui,
            game,
            state: RegexState::default(),
            engines: HashMap::new(),
            presets: Vec::new(),
            asked: Vec::new(),
        };
        tester.send(Event::Load);
        tester
    }

    /// Send `event` and do what it asks of the core, but keep searches
    /// unanswered; returns the effect
    pub fn send(&mut self, event: Event) -> Option<Effect> {
        let game = self.game;
        let message = Message::Tab(TabMessage::Regex(RegexMessage { game, event }));
        let effect = self.ui.update(message, NOW).effect;
        self.serve(effect.as_ref());
        effect
    }

    fn serve(&mut self, effect: Option<&Effect>) {
        let Some(Effect::Command(Command::Regex(request))) = effect else {
            return;
        };
        match request.clone() {
            Request::Open(of) => {
                let data = baseline(of.game).unwrap();
                let engine = Engine::new(of.game, of.tool, &data).unwrap();
                let engine = SharedEngine::from(engine);
                self.engines.insert(of, engine.clone());
                let mods = Mods::Ready(engine);
                self.state.set_tool(of, ToolState { mods, answer: None });
                self.publish(None);
            }
            Request::Search { of, id, request } => self.asked.push((of, id, request)),
            Request::Save {
                id,
                preset,
                overwrite,
            } => {
                let taken = self
                    .presets
                    .iter()
                    .position(|saved| saved.name == preset.name);
                let outcome = match taken {
                    Some(_) if !overwrite => Outcome::Taken,
                    taken => {
                        taken.map(|at| self.presets.remove(at));
                        self.keep(preset);
                        Outcome::Done
                    }
                };
                self.publish(Some(Change { id, outcome }));
            }
            Request::Delete { id, name, .. } => {
                self.presets.retain(|preset| preset.name != name);
                self.publish(Some(Change {
                    id,
                    outcome: Outcome::Done,
                }));
            }
        }
    }

    pub fn keep(&mut self, preset: Preset) {
        self.presets.push(SavedPreset {
            name: preset.name.clone(),
            preset: Some(preset),
        });
    }

    pub fn publish(&mut self, last: Option<Change>) {
        let saved = Some(self.presets.clone());
        self.state.set_presets(self.game, Presets { saved, last });
        self.ui.regex(&self.state);
    }

    /// The engine of a tool that was opened
    ///
    /// # Panics
    ///
    /// Panics when it was not.
    #[must_use]
    pub fn engine(&self, tool: Tool) -> &Engine {
        let game = self.game;
        self.engines[&ToolId { game, tool }].engine()
    }

    /// The answer to the search at `index` arrives; returns whether the view
    /// changed
    pub fn answer(&mut self, index: usize) -> bool {
        let (of, id, request) = self.asked[index].clone();
        let engine = self.engines[&of].clone();
        let result = engine.engine().search(&request);
        let answer = Some(Answered { id, result });
        let mods = Mods::Ready(engine);
        self.state.set_tool(of, ToolState { mods, answer });
        self.ui.regex(&self.state)
    }

    pub fn answer_newest(&mut self) -> bool {
        self.answer(self.asked.len().saturating_sub(1))
    }

    /// Everything selected now
    ///
    /// # Panics
    ///
    /// Panics when nothing was selected yet.
    #[must_use]
    pub fn selection(&self) -> &sift_regex::Request {
        &self.asked.last().expect("a search").2
    }

    /// The text that Copy search puts on the clipboard
    ///
    /// # Panics
    ///
    /// Panics when Copy search does anything else.
    pub fn copied(&mut self) -> Option<String> {
        match self.send(Event::Copy) {
            Some(Effect::Copy(text)) => Some(text),
            None => None,
            effect => panic!("Copy sent {effect:?}"),
        }
    }
}
