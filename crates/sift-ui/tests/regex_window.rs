//! The regex tab laid out, clicked and driven by keys as iced does it
#![cfg(test)]

pub mod common;

use std::slice;

use common::{
    NOW,
    keys::{press, stops},
    regex::{MAIN_TOOLS, Tester},
    screen::{Screen, assert_nothing_sticks_out},
};
use iced::{Point, Size, advanced::Layout, keyboard::key::Named};
use sift_game::Game;
use sift_regex::Tool;
use sift_ui::{
    Message, Ui,
    tabs::{
        Message as TabMessage,
        regex::{Choice, Event, Message as RegexMessage},
    },
};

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

#[test]
fn another_tool_starts_at_the_top_of_its_list() {
    let mut tester = Tester::new(Game::Poe1);
    tester.send(Event::SelectTool(Tool::Flasks));
    tester.send(Event::Load);
    tester.send(Event::SelectTool(Tool::Maps));
    let Some(mut screen) = Screen::new(tester.ui, Size::new(700.0, 900.0)) else {
        return;
    };
    screen.scroll_down(Point::new(300.0, 400.0), 200.0);
    assert!(screen.scrolled() > 100.0);
    let event = Event::SelectTool(Tool::Flasks);
    let game = Game::Poe1;
    let select = Message::Tab(TabMessage::Regex(RegexMessage { game, event }));
    screen.ui.update(select, NOW);
    assert!(screen.scrolled() < 1.0);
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
