//! The window around the settings tab: scrolling, size and place
#![cfg(test)]

pub mod common;

use std::iter;

use common::{
    NOW,
    screen::{Screen, assert_nothing_sticks_out},
    settings::{filter, mapped, mapping, open_filter, ready, send, window},
};
use iced::{
    Point, Size,
    advanced::{Layout, layout::Node},
};
use sift_core::{
    Command,
    filter_editor::Wanted,
    settings::{
        Change, FileState, GamePreferences, GameState, HotkeyAction, LeagueChoice, Position,
        Request, SaveState, SettingsState, Unusable,
    },
};
use sift_game::{Game, LeagueId};
use sift_ui::{
    Effect, Message, Ui,
    tabs::{Tab, settings::Event},
};

const DESKTOP: Size = Size::new(700.0, 920.0);
/// Too low for all settings
const LOW: Size = Size::new(700.0, 420.0);
/// In the settings of a low window
const FIELDS: Point = Point::new(300.0, 250.0);

#[test]
fn the_settings_stay_where_they_were_scrolled_to() {
    let game = Game::Poe1;
    let Some(mut screen) = Screen::new(mapped(game), LOW) else {
        return;
    };
    for message in screen.scroll_down(FIELDS, 90.0) {
        screen.ui.update(message, NOW);
    }
    let before = screen.scrolled();
    assert!(before > 60.0, "{before}");
    for tab in [Tab::Price, Tab::Settings] {
        screen.ui.update(Message::Open(tab), NOW);
        screen.node();
    }
    assert!((screen.scrolled() - before).abs() < 1.0);

    let select = |name: &str| Event::Choose(Change::SelectProfile(name.to_owned()));
    send(&mut screen.ui, game, select("Mapping"));
    for tab in [Tab::Price, Tab::Settings] {
        screen.ui.update(Message::Open(tab), NOW);
        screen.node();
    }
    assert!((screen.scrolled() - before).abs() < 1.0, "the same profile");

    send(&mut screen.ui, game, select("Bossing"));
    // The list still reports the former profile until the core answers
    let late = Event::Scrolled("Mapping".to_owned(), before);
    send(&mut screen.ui, game, late);
    let mut other = mapping();
    other.active = Some("Bossing".to_owned());
    screen.ui.settings(&ready(game, other));
    assert!(screen.scrolled() < 1.0, "another profile starts at the top");
}

#[test]
fn a_new_size_moves_the_regions_with_the_window() {
    let game = Game::Poe1;
    let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
        return;
    };
    let before = screen.regions();
    let mut state = mapping();
    state.chosen.size = 125.into();
    assert!(screen.ui.settings(&ready(game, state.clone())));
    assert!((screen.ui.scale() - 1.25).abs() < f32::EPSILON);
    // The shell lays the view out in what is left of the surface
    screen.size = Size::new(DESKTOP.width / 1.25, DESKTOP.height / 1.25);
    let after = screen.regions();
    assert_eq!(before.len(), after.len());
    assert!(after[0].width > before[0].width);
    state.chosen.league = LeagueId("Keepers".to_owned());
    assert!(!screen.ui.settings(&ready(game, state)), "the same window");
}

#[test]
fn another_game_moves_the_regions() {
    let mut ui = mapped(Game::Poe1);
    assert!(ui.update(Message::SelectGame(Game::Poe2), NOW).reshaped);
    assert!(!ui.update(Message::Open(Tab::Price), NOW).reshaped);
}

/// The number of widgets in a layout
fn widgets(node: &Node) -> usize {
    let children = node.children().iter().map(widgets);
    iter::once(1).chain(children).sum()
}

#[test]
fn every_problem_and_notice_gets_a_line() {
    let game = Game::Poe1;
    let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
        return;
    };
    let mut lines = |state: &GameState, save, refused| {
        let mut settings = ready(game, state.clone());
        settings.save = save;
        screen.ui.settings(&settings);
        if refused {
            send(&mut screen.ui, game, Event::Bind(HotkeyAction::Regex));
            send(&mut screen.ui, game, Event::Pressed(None));
        }
        widgets(&screen.node())
    };
    let calm = mapping();
    let mut problems = mapping();
    problems.chosen.league_ended = true;
    problems.filter_missing = true;
    problems.taken = vec![HotkeyAction::Regex];
    let expected = lines(&calm, SaveState::Saved, false) + 3;
    assert_eq!(lines(&problems, SaveState::Saved, false), expected);
    let failed = lines(&calm, SaveState::Failed, false);
    assert_eq!(lines(&calm, SaveState::Failed, true), failed + 1);
}

#[test]
fn a_selector_shows_its_choice() {
    let game = Game::Poe1;
    let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
        return;
    };
    let chosen = widgets(&screen.node());
    let mut none = mapping();
    none.chosen.filter = None;
    screen.ui.settings(&ready(game, none));
    assert!(widgets(&screen.node()) < chosen);
}

#[test]
fn a_dragged_window_is_kept_for_its_game() {
    let mut ui = mapped(Game::Poe1);
    let mut state = mapping();
    state.chosen.size = 125.into();
    ui.settings(&ready(Game::Poe1, state));
    let response = ui.update(Message::Moved(Point::new(80.0, 40.0)), NOW);
    assert!(response.reshaped);
    let moved = Request::Change {
        game: Game::Poe1,
        change: Change::Move(Position { x: 100, y: 50 }),
    };
    let effect = Effect::Command(Command::Settings(moved));
    assert_eq!(response.effect, Some(effect));
}

#[test]
fn every_state_fits_the_window_at_every_size() {
    let sizes = [
        DESKTOP,
        LOW,
        Size::new(520.0, 500.0),
        Size::new(400.0, 800.0),
    ];
    let Some(mut screen) = Screen::new(Ui::new(Game::Poe1, NOW), DESKTOP) else {
        return;
    };
    let long = "A name that is as long as anyone would make it";
    let mut problems = mapping();
    problems.active = Some(long.to_owned());
    problems.profiles[0].name = long.to_owned();
    problems.taken = HotkeyAction::ALL.to_vec();
    problems.league = LeagueChoice::Fixed(LeagueId(long.to_owned()));
    problems.current_league = Some(long.to_owned());
    problems.chosen = GamePreferences {
        league: LeagueId(long.to_owned()),
        league_ended: true,
        filter: Some(filter(&format!("{long}.filter"))),
        ..problems.chosen
    };
    let mut files: Vec<_> = [Unusable::Damaged, Unusable::Newer, Unusable::Refused]
        .map(FileState::Unusable)
        .into();
    files.push(FileState::Loading);
    for game in [Game::Poe1, Game::Poe2] {
        let mut settings = vec![ready(game, mapping()), ready(game, GameState::default())];
        let mut failed = ready(game, problems.clone());
        failed.save = SaveState::Failed;
        settings.push(failed);
        settings.extend(files.iter().map(|file| {
            let mut settings = SettingsState::default();
            settings.file = *file;
            settings
        }));
        for (index, settings) in settings.iter().enumerate() {
            for busy in [false, true] {
                screen.ui = window(game, settings);
                if busy {
                    open_filter(&mut screen.ui, game, |filter| {
                        filter.file = format!("{long}.filter");
                        filter.modified = true;
                        filter.wanted = Wanted::Other;
                    });
                    send(&mut screen.ui, game, Event::NewProfile);
                    send(&mut screen.ui, game, Event::Bind(HotkeyAction::Regex));
                }
                for size in sizes {
                    screen.size = size;
                    let node = screen.node();
                    let path = format!("{game:?} {index} {busy} {size:?}");
                    assert_nothing_sticks_out(Layout::new(&node), &path);
                }
            }
        }
    }
}
