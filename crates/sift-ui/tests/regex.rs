//! The regex tab as a shell drives it, on the bundled mods of both games
#![cfg(test)]

pub mod common;

use common::{
    NOW,
    regex::{MAIN_TOOLS, Tester},
};
use sift_core::{
    Command,
    regex::{Change, ChangeId, Outcome, Request, SavedPreset, ToolId},
};
use sift_game::Game;
use sift_regex::{Engine, EntryId, Mode, Outcome as Found, Preset, Property, Threshold, Tool};
use sift_ui::{
    Effect, Message,
    tabs::{
        Message as TabMessage, Tab,
        regex::{Choice, Event, Message as RegexMessage},
    },
};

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
fn overwriting_the_preset_of_another_tool_takes_it_from_there() {
    let mut tester = Tester::new(Game::Poe1);
    for tool in [Tool::Maps, Tool::Flasks] {
        tester.send(Event::SelectTool(tool));
        tester.send(Event::Load);
        tester.send(Event::Toggle(0, Choice::Avoid));
        tester.send(Event::NamePreset);
        tester.send(Event::Name("Safe".to_owned()));
        tester.send(Event::SavePreset);
    }
    assert_eq!(tester.presets.len(), 1);
    tester.send(Event::SelectTool(Tool::Maps));
    let deleted = tester.send(Event::DeletePreset);
    assert_eq!(deleted, None, "the name is a flask preset now");
    tester.send(Event::SelectTool(Tool::Flasks));
    assert!(tester.send(Event::DeletePreset).is_some());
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
    assert_eq!(tester.send(Event::SavePreset), None, "one at a time");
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
