//! The regex tab as a shell drives it, on the bundled mods of both games
#![cfg(test)]

pub mod common;

use std::{collections::HashMap, slice};

use common::{NOW, active, check, listed, screen::Screen};
use iced::{
    Event as Input, Point, Rectangle, Size,
    advanced::{
        Layout,
        widget::{Id, Operation, operation::Focusable},
    },
    keyboard::{self, Key, Location, Modifiers, key, key::Named},
};
use sift_core::{
    Command,
    regex::{
        Answered, Change, ChangeId, Mods, Outcome, Presets, QueryId, RegexState, Request,
        SavedPreset, SharedEngine, ToolId, ToolState,
    },
};
use sift_data::baseline;
use sift_game::Game;
use sift_regex::{Engine, EntryId, Mode, Outcome as Found, Preset, Property, Threshold, Tool};
use sift_ui::{
    Effect, Message, Ui,
    tabs::{
        Message as TabMessage, Tab,
        regex::{Choice, Event, Message as RegexMessage},
    },
};

const MAIN_TOOLS: [(Game, Tool); 2] = [(Game::Poe1, Tool::Maps), (Game::Poe2, Tool::Waystones)];

/// The window on the regex tab, with a core that answers when told to
struct Tester {
    ui: Ui,
    game: Game,
    state: RegexState,
    engines: HashMap<ToolId, SharedEngine>,
    presets: Vec<SavedPreset>,
    /// Searches the tab asked for, oldest first
    asked: Vec<(ToolId, QueryId, sift_regex::Request)>,
}

impl Tester {
    fn new(game: Game) -> Self {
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
    fn send(&mut self, event: Event) -> Option<Effect> {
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

    fn keep(&mut self, preset: Preset) {
        self.presets.push(SavedPreset {
            name: preset.name.clone(),
            preset: Some(preset),
        });
    }

    fn publish(&mut self, last: Option<Change>) {
        let saved = Some(self.presets.clone());
        self.state.set_presets(self.game, Presets { saved, last });
        self.ui.regex(&self.state);
    }

    fn engine(&self, tool: Tool) -> &Engine {
        let game = self.game;
        self.engines[&ToolId { game, tool }].engine()
    }

    /// The answer to the search at `index` arrives; returns whether the view
    /// changed
    fn answer(&mut self, index: usize) -> bool {
        let (of, id, request) = self.asked[index].clone();
        let engine = self.engines[&of].clone();
        let result = engine.engine().search(&request);
        let answer = Some(Answered { id, result });
        let mods = Mods::Ready(engine);
        self.state.set_tool(of, ToolState { mods, answer });
        self.ui.regex(&self.state)
    }

    fn answer_newest(&mut self) -> bool {
        self.answer(self.asked.len().saturating_sub(1))
    }

    /// Everything selected now
    fn selection(&self) -> &sift_regex::Request {
        &self.asked.last().expect("a search").2
    }

    /// The text that Copy search puts on the clipboard
    fn copied(&mut self) -> Option<String> {
        match self.send(Event::Copy) {
            Some(Effect::Copy(text)) => Some(text),
            None => None,
            effect => panic!("Copy sent {effect:?}"),
        }
    }
}

/// The engine's own text for `request`
fn text(engine: &Engine, request: &sift_regex::Request) -> String {
    match engine.search(request).unwrap().outcome {
        Found::Fits(search) => search.as_str().to_owned(),
        found => panic!("{found:?}"),
    }
}

/// A map preset with parts that the tab has no controls for
fn rich_preset() -> Preset {
    Preset {
        name: "Juicy".to_owned(),
        game: Game::Poe1,
        tool: Tool::Maps,
        request: sift_regex::Request {
            mode: Mode::All,
            unwanted: vec![EntryId::new("not in this version")],
            thresholds: vec![Threshold {
                property: Property::PackSize,
                min: 25,
            }],
            ..Default::default()
        },
    }
}

#[test]
fn copy_is_exactly_the_text_of_the_engine() {
    for (game, tool) in MAIN_TOOLS {
        let mut tester = Tester::new(game);
        assert_eq!(tester.copied(), None, "nothing selected");
        tester.send(Event::Toggle(2, Choice::Want));
        tester.send(Event::Toggle(5, Choice::Avoid));
        assert_eq!(tester.copied(), None, "no answer yet");
        assert!(tester.answer_newest());

        let id = |index: usize| tester.engine(tool).entries()[index].id().clone();
        let request = sift_regex::Request {
            wanted: vec![id(2)],
            unwanted: vec![id(5)],
            ..Default::default()
        };
        assert_eq!(tester.selection(), &request);
        let expected = text(tester.engine(tool), &request);
        assert_eq!(tester.copied(), Some(expected));
        tester.send(Event::Clear);
        assert_eq!(tester.copied(), None);
    }
}

#[test]
fn only_the_answer_to_the_newest_selection_counts() {
    let mut tester = Tester::new(Game::Poe1);
    tester.send(Event::Toggle(0, Choice::Want));
    assert!(tester.answer(0));
    let first = tester.copied();
    assert!(first.is_some());
    tester.send(Event::Toggle(1, Choice::Avoid));
    assert!(!tester.answer(0), "a stale answer changes nothing");
    assert_eq!(tester.copied(), None, "the old text no longer fits");
    assert!(tester.answer(1));
    assert_ne!(tester.copied(), first);
}

#[test]
fn a_text_that_is_too_long_cannot_be_copied() {
    let mut tester = Tester::new(Game::Poe1);
    tester.send(Event::SelectTool(Tool::Custom));
    tester.send(Event::Load);
    tester.send(Event::Text("a".repeat(251)));
    tester.answer_newest();
    assert_eq!(tester.copied(), None);
    tester.send(Event::Text("a".repeat(250)));
    tester.answer_newest();
    assert_eq!(tester.copied(), Some("a".repeat(250)));
}

#[test]
fn the_selection_survives_other_tabs_tools_and_games() {
    let mut tester = Tester::new(Game::Poe1);
    tester.send(Event::Toggle(4, Choice::Avoid));
    tester.answer_newest();
    let copied = tester.copied();
    assert!(copied.is_some());
    for tab in Tab::ALL {
        tester.ui.update(Message::Open(*tab), NOW);
    }
    assert_eq!(tester.copied(), copied);
    tester.send(Event::SelectTool(Tool::Flasks));
    assert_eq!(tester.copied(), None);
    tester.send(Event::SelectTool(Tool::Maps));
    tester.ui.update(Message::SelectGame(Game::Poe2), NOW);
    tester.ui.update(Message::SelectGame(Game::Poe1), NOW);
    assert_eq!(tester.copied(), copied);
}

#[test]
fn a_preset_keeps_the_parts_the_tab_cannot_show() {
    let mut tester = Tester::new(Game::Poe1);
    tester.keep(rich_preset());
    tester.publish(None);
    tester.send(Event::SelectPreset(Some("Juicy".to_owned())));
    assert_eq!(tester.selection(), &rich_preset().request);
    tester.answer_newest();
    assert!(tester.copied().is_some(), "the rest still works");

    tester.send(Event::Toggle(3, Choice::Avoid));
    assert_eq!(tester.send(Event::DeletePreset), None, "now unsaved");
    let naming = tester.send(Event::NamePreset);
    assert!(matches!(naming, Some(Effect::Focus(_))), "{naming:?}");
    tester.send(Event::SavePreset);
    let [saved] = tester.presets.as_slice() else {
        panic!("saved over the preset: {:?}", tester.presets);
    };
    let saved = &saved.preset.as_ref().unwrap().request;
    let id = tester.engine(Tool::Maps).entries()[3].id();
    let mut expected = rich_preset().request;
    expected.unwanted.push(id.clone());
    assert_eq!(saved, &expected);

    tester.send(Event::Toggle(3, Choice::Avoid));
    tester.send(Event::Toggle(3, Choice::Avoid));
    let deleted = tester.send(Event::DeletePreset);
    assert!(deleted.is_some(), "the same selection is saved again");
    assert_eq!(tester.presets, []);
}

#[test]
fn a_preset_opens_its_tool_and_an_unreadable_one_changes_nothing() {
    let mut tester = Tester::new(Game::Poe1);
    tester.send(Event::Toggle(0, Choice::Want));
    let flasks = Preset {
        tool: Tool::Flasks,
        request: sift_regex::Request::default(),
        ..rich_preset()
    };
    tester.presets = vec![SavedPreset {
        name: "Newer".to_owned(),
        preset: None,
    }];
    tester.keep(flasks);
    tester.publish(None);
    tester.send(Event::SelectPreset(Some("Newer".to_owned())));
    assert_eq!(tester.asked.len(), 1, "still the first selection");
    tester.answer_newest();
    assert!(tester.copied().is_some());

    tester.send(Event::SelectPreset(Some("Juicy".to_owned())));
    assert_eq!(tester.copied(), None);
    let load = tester.send(Event::Load);
    let of = ToolId {
        game: Game::Poe1,
        tool: Tool::Flasks,
    };
    let open = Command::Regex(Request::Open(of));
    assert_eq!(load, Some(Effect::Command(open)));
}

#[test]
fn a_failed_save_keeps_the_name_field_open() {
    let mut tester = Tester::new(Game::Poe2);
    tester.send(Event::Toggle(0, Choice::Avoid));
    tester.send(Event::NamePreset);
    assert_eq!(tester.send(Event::SavePreset), None, "no name yet");
    tester.send(Event::Name("Mine".to_owned()));
    let game = tester.game;
    let event = Event::SavePreset;
    let message = Message::Tab(TabMessage::Regex(RegexMessage { game, event }));
    let effect = tester.ui.update(message, NOW).effect;
    let Some(Effect::Command(Command::Regex(Request::Save { id, .. }))) = effect else {
        panic!("{effect:?}");
    };
    let outcome = Outcome::Failed;
    tester.publish(Some(Change { id, outcome }));
    tester.publish(Some(Change {
        id: ChangeId(0),
        outcome: Outcome::Done,
    }));
    assert!(tester.send(Event::SavePreset).is_some(), "try again");
    assert_eq!(tester.presets.len(), 1);
    assert_eq!(tester.send(Event::SavePreset), None, "the field closed");
}

/// Where the controls that can have the keyboard focus are
#[derive(Default)]
struct Stops {
    bounds: Vec<Rectangle>,
    focused: Option<usize>,
}

impl Operation for Stops {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.focused = Some(self.bounds.len());
        }
        self.bounds.push(bounds);
    }
}

fn stops(screen: &mut Screen) -> Stops {
    let mut stops = Stops::default();
    screen.run(&[], Some(&mut stops));
    stops
}

fn press(screen: &mut Screen, named: Named) -> Vec<Message> {
    let key = Key::Named(named);
    let event = Input::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        text: None,
        repeat: false,
    });
    screen.run(&[(event, Point::ORIGIN)], None).1
}

const fn toggle(game: Game, index: usize, choice: Choice) -> Message {
    let event = Event::Toggle(index, choice);
    Message::Tab(TabMessage::Regex(RegexMessage { game, event }))
}

#[test]
fn keys_and_clicks_reach_want_and_avoid() {
    for (game, _) in MAIN_TOOLS {
        let Some(mut screen) = Screen::new(Tester::new(game).ui, Size::new(700.0, 900.0)) else {
            return;
        };
        // Tool, filter and Selected: there is no preset to choose and nothing
        // to clear
        for _ in 0..3 {
            assert_eq!(press(&mut screen, Named::Tab), []);
        }
        for (index, choice) in [(0, Choice::Want), (0, Choice::Avoid), (1, Choice::Want)] {
            press(&mut screen, Named::Tab);
            let expected = toggle(game, index, choice);
            assert_eq!(press(&mut screen, Named::Space), slice::from_ref(&expected));
            let stops = stops(&mut screen);
            let mark = stops.bounds[stops.focused.unwrap()];
            assert_eq!(screen.click(mark.center()), [expected], "one message");
        }
        // The space around a box belongs to it too
        let last = stops(&mut screen);
        let mark = last.bounds[last.focused.unwrap()];
        let beside = Point::new(mark.x + 2.0, mark.center_y());
        assert_eq!(screen.click(beside), [toggle(game, 1, Choice::Want)]);
        assert_eq!(press(&mut screen, Named::Escape), [Message::Close]);
    }
}

/// Every widget lies inside the width of the one around it
fn assert_nothing_sticks_out(layout: Layout<'_>, path: &str) {
    let outer = layout.bounds();
    for (index, child) in layout.children().enumerate() {
        let inner = child.bounds();
        let path = format!("{path}.{index}");
        assert!(
            inner.x >= outer.x - 0.5 && inner.x + inner.width <= outer.x + outer.width + 0.5,
            "{path}: {inner:?} sticks out of {outer:?}"
        );
        assert_nothing_sticks_out(child, &path);
    }
}

#[test]
fn every_state_fits_the_window_at_every_size() {
    let sizes = [
        Size::new(1280.0, 1000.0),
        Size::new(608.0, 600.0),
        Size::new(520.0, 500.0),
        Size::new(400.0, 800.0),
    ];
    let Some(mut screen) = Screen::new(Ui::new(Game::Poe1, NOW), sizes[0]) else {
        return;
    };
    let mut fits = |tester: Tester, state: &str| {
        screen.ui = tester.ui;
        for size in sizes {
            screen.size = size;
            let node = screen.node();
            assert_nothing_sticks_out(Layout::new(&node), &format!("{state} {size:?}"));
        }
    };
    for (game, _) in MAIN_TOOLS {
        fits(Tester::new(game), "loaded");
        let mut tester = Tester::new(game);
        for index in (0..30).step_by(2) {
            tester.send(Event::Toggle(index, Choice::Avoid));
        }
        tester.answer_newest();
        tester.send(Event::NamePreset);
        tester.send(Event::Name("A name with 32 characters in it!".to_owned()));
        fits(tester, "naming");
        let mut tester = Tester::new(game);
        tester.send(Event::Filter("no such mod".to_owned()));
        fits(tester, "no matches");
        let mut tester = Tester::new(game);
        tester.send(Event::SelectTool(Tool::Custom));
        fits(tester, "loading");
        let mut tester = Tester::new(game);
        tester.send(Event::SelectTool(Tool::Custom));
        tester.send(Event::Load);
        tester.send(Event::Text("a".repeat(400)));
        tester.answer_newest();
        fits(tester, "too long");
    }
}
