//! The regex tab laid out, clicked and driven by keys as iced does it
#![cfg(test)]

pub mod common;

use std::slice;

use common::{
    NOW,
    regex::{MAIN_TOOLS, Tester},
    screen::{Screen, assert_nothing_sticks_out},
};
use iced::{
    Event as Input, Point, Rectangle, Size, Vector,
    advanced::{
        Layout,
        widget::{
            Id, Operation,
            operation::{Focusable, Scrollable},
        },
    },
    keyboard::{self, Key, Location, Modifiers, key, key::Named},
};
use sift_game::Game;
use sift_regex::Tool;
use sift_ui::{
    Message, Ui,
    tabs::{
        Message as TabMessage,
        regex::{Choice, Event, Message as RegexMessage},
    },
};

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

#[test]
fn clear_keeps_the_place_in_the_focus_order() {
    let mut tester = Tester::new(Game::Poe2);
    tester.send(Event::Toggle(0, Choice::Avoid));
    let Some(mut screen) = Screen::new(tester.ui, Size::new(700.0, 900.0)) else {
        return;
    };
    for _ in 0..4 {
        press(&mut screen, Named::Tab);
    }
    let [clear] = press(&mut screen, Named::Space).try_into().unwrap();
    screen.ui.update(clear, NOW);
    assert_eq!(press(&mut screen, Named::Space), [], "nothing to clear");
    press(&mut screen, Named::Tab);
    let first = toggle(Game::Poe2, 0, Choice::Want);
    assert_eq!(press(&mut screen, Named::Space), [first]);
}

/// How far the mod list is scrolled
#[derive(Default)]
struct Scrolled(f32);

impl Operation for Scrolled {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.0 = self.0.max(translation.y);
    }
}

#[test]
fn another_tool_starts_at_the_top_of_its_list() {
    let mut tester = Tester::new(Game::Poe1);
    tester.send(Event::SelectTool(Tool::Flasks));
    tester.send(Event::Load);
    tester.send(Event::SelectTool(Tool::Maps));
    let Some(mut screen) = Screen::new(tester.ui, Size::new(700.0, 900.0)) else {
        return;
    };
    let scrolled = |screen: &mut Screen| {
        let mut scrolled = Scrolled::default();
        screen.run(&[], Some(&mut scrolled));
        scrolled.0
    };
    screen.scroll_down(Point::new(300.0, 400.0), 200.0);
    assert!(scrolled(&mut screen) > 100.0);
    let event = Event::SelectTool(Tool::Flasks);
    let game = Game::Poe1;
    let select = Message::Tab(TabMessage::Regex(RegexMessage { game, event }));
    screen.ui.update(select, NOW);
    assert!(scrolled(&mut screen) < 1.0);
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
