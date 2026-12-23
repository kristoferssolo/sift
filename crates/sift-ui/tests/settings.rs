//! The settings tab, driven as the user does
#![cfg(test)]

pub mod common;

use std::{slice, time::Instant};

use common::{
    NOW,
    keys::{press, press_with, stops},
    screen::Screen,
    settings::{choice, filter, mapped, mapping, message, open_filter, ready, send, window},
};
use iced::{
    Event as Input, Point, Size,
    keyboard::{Key, Modifiers, key::Named},
    window as shell,
};
use sift_core::{
    Command,
    filter_editor::{FilterAction, FilterRequest, Focus, Notice, Unreadable, Wanted},
    settings::{
        Change, Currency, FileState, HotkeyAction, LeagueChoice, Request, SaveState, Sellers,
        SettingsState, Unusable,
    },
};
use sift_game::{Game, LeagueId};
use sift_ui::{
    Effect, Message, Ui,
    tabs::{Tab, settings::Event},
};

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];
const DESKTOP: Size = Size::new(700.0, 920.0);

const fn change(game: Game, change: Change) -> Effect {
    Effect::Command(asked(game, change))
}

const fn asked(game: Game, change: Change) -> Command {
    Command::Settings(Request::Change { game, change })
}

fn league(id: &str) -> Change {
    Change::League(LeagueChoice::Fixed(LeagueId(id.to_owned())))
}

#[test]
fn every_control_works_with_the_keyboard() {
    for game in GAMES {
        let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
            return;
        };
        let bossing = Change::SelectProfile("Bossing".to_owned());
        let expected = [
            (Named::ArrowDown, choice(game, bossing)),
            (Named::Enter, message(game, Event::NewProfile)),
            (Named::ArrowDown, choice(game, league("Hardcore"))),
            (
                Named::ArrowDown,
                choice(game, Change::Sellers(Sellers::All)),
            ),
            (
                Named::ArrowUp,
                choice(game, Change::Currency(Currency::Base)),
            ),
            (
                Named::ArrowUp,
                choice(game, Change::Filter(filter("Bossing.filter"))),
            ),
            (
                Named::Enter,
                message(game, Event::Bind(HotkeyAction::PriceCheck)),
            ),
            (
                Named::Space,
                message(game, Event::Bind(HotkeyAction::FilterEditor)),
            ),
            (
                Named::Enter,
                message(game, Event::Bind(HotkeyAction::Regex)),
            ),
            (
                Named::Enter,
                message(game, Event::Bind(HotkeyAction::History)),
            ),
            (Named::ArrowDown, choice(game, Change::Size(110.into()))),
        ];
        assert_eq!(stops(&mut screen).bounds.len(), expected.len());
        for (key, sent) in expected {
            assert_eq!(press(&mut screen, Named::Tab), []);
            assert_eq!(press(&mut screen, key), [sent]);
        }
        assert_eq!(press(&mut screen, Named::Escape), [Message::Close]);
    }
}

#[test]
fn a_choice_goes_to_the_core_at_once() {
    for game in GAMES {
        let mut ui = mapped(game);
        for chosen in [
            league("Keepers"),
            Change::League(LeagueChoice::default()),
            Change::Sellers(Sellers::All),
            Change::Currency(Currency::Base),
            Change::Filter(filter("Strict.filter")),
            Change::Size(125.into()),
            Change::SelectProfile("Bossing".to_owned()),
        ] {
            let sent = send(&mut ui, game, Event::Choose(chosen.clone()));
            assert_eq!(sent, Some(change(game, chosen)));
        }
    }
}

#[test]
fn a_click_on_the_text_of_a_selector_opens_its_list() {
    // The profile, then the league
    for selector in [0, 2] {
        let Some(mut screen) = Screen::new(mapped(Game::Poe1), DESKTOP) else {
            return;
        };
        let bounds = stops(&mut screen).bounds[selector];
        assert!(!screen.has_menu());
        let text = Point::new(bounds.x + 20.0, bounds.center_y());
        assert_eq!(screen.click(text), []);
        assert!(screen.has_menu());
    }
}

#[test]
fn showing_the_tab_looks_for_new_files_and_leagues() {
    let Some(mut screen) = Screen::new(mapped(Game::Poe1), DESKTOP) else {
        return;
    };
    let drawn = |screen: &mut Screen| {
        let event = Input::Window(shell::Event::RedrawRequested(Instant::now()));
        screen.run(&[(event, Point::ORIGIN)], None).1
    };
    let refresh = |game| message(game, Event::Refresh);
    assert_eq!(drawn(&mut screen), [refresh(Game::Poe1)]);
    assert_eq!(drawn(&mut screen), [], "once");
    screen.ui.update(Message::SelectGame(Game::Poe2), NOW);
    assert_eq!(drawn(&mut screen), [refresh(Game::Poe2)]);
    let sent = send(&mut screen.ui, Game::Poe2, Event::Refresh);
    let request = Command::Settings(Request::Refresh(Game::Poe2));
    assert_eq!(sent, Some(Effect::Command(request)));
}

#[test]
fn showing_the_tab_tries_a_filter_again_that_did_not_open() {
    let game = Game::Poe1;
    let look = Command::Settings(Request::Refresh(game));
    let action = FilterAction::Reload;
    let open = Command::Filter(FilterRequest { game, action });
    let missing = || Focus::Unreadable(Unreadable::Missing);
    for (focus, wanted, expected) in [
        (
            missing(),
            Wanted::Open,
            Effect::Commands(vec![look.clone(), open]),
        ),
        (missing(), Wanted::Other, Effect::Command(look.clone())),
        (Focus::NoItem, Wanted::Open, Effect::Command(look)),
    ] {
        let mut ui = mapped(game);
        open_filter(&mut ui, game, |filter| {
            filter.focus = focus;
            filter.wanted = wanted;
        });
        assert_eq!(send(&mut ui, game, Event::Refresh), Some(expected));
    }
}

/// A tab that waits for the hotkey of the regex tab
fn binding() -> Option<Screen> {
    let mut screen = Screen::new(mapped(Game::Poe1), DESKTOP)?;
    // One control has the focus, which would take Enter and Tab
    press(&mut screen, Named::Tab);
    let bind = Event::Bind(HotkeyAction::Regex);
    assert_eq!(send(&mut screen.ui, Game::Poe1, bind), None);
    Some(screen)
}

/// Press the keys and hand the window what came of it
fn type_chord(screen: &mut Screen, modifiers: Modifiers, key: Key) -> Vec<Effect> {
    let messages = press_with(screen, modifiers, key).into_iter();
    messages
        .filter_map(|message| screen.ui.update(message, NOW).effect)
        .collect()
}

#[test]
fn the_next_keys_become_the_hotkey() {
    let letter = |key: &str| Key::Character(key.into());
    for (modifiers, key, text) in [
        (Modifiers::CTRL, letter("e"), "Ctrl+E"),
        (Modifiers::empty(), Key::Named(Named::F6), "F6"),
        (Modifiers::CTRL, Key::Named(Named::Space), "Ctrl+Space"),
        (Modifiers::CTRL, Key::Named(Named::Tab), "Ctrl+Tab"),
    ] {
        let Some(mut screen) = binding() else {
            return;
        };
        let focused = stops(&mut screen).focused;
        let held = type_chord(&mut screen, modifiers, Key::Named(Named::Control));
        assert_eq!(held, [], "a modifier waits for its key");
        let hotkey = Change::Hotkey(HotkeyAction::Regex, text.parse().unwrap());
        let sent = type_chord(&mut screen, modifiers, key);
        assert_eq!(sent, [change(Game::Poe1, hotkey)], "{text}");
        assert_eq!(stops(&mut screen).focused, focused, "{text}");
        let after = type_chord(&mut screen, Modifiers::CTRL, letter("k"));
        assert_eq!(after, [], "only the next keys");
    }
}

#[test]
fn a_hotkey_that_cannot_be_used_changes_nothing() {
    let letter = |key: &str| Key::Character(key.into());
    for (modifiers, key) in [
        (Modifiers::CTRL, letter("d")),
        (Modifiers::empty(), letter("q")),
        (Modifiers::CTRL, letter("c")),
        (Modifiers::CTRL, letter("ä")),
        (Modifiers::empty(), Key::Named(Named::MediaPlay)),
        // The one it has already
        (Modifiers::ALT, letter("r")),
    ] {
        let Some(mut screen) = binding() else {
            return;
        };
        assert_eq!(type_chord(&mut screen, modifiers, key.clone()), []);
        let after = type_chord(&mut screen, Modifiers::CTRL, letter("k"));
        assert_eq!(after, [], "{key:?} ends the choice");
    }
}

#[test]
fn escape_a_click_and_another_window_cancel_a_hotkey() {
    let cancel = message(Game::Poe1, Event::CancelBind);
    let Some(mut screen) = binding() else {
        return;
    };
    let escape = press(&mut screen, Named::Escape);
    assert_eq!(escape, slice::from_ref(&cancel), "the window stays open");
    // On nothing but the window
    let clicked = screen.click(Point::new(350.0, 750.0));
    assert_eq!(clicked, slice::from_ref(&cancel));
    let left = Input::Window(shell::Event::Unfocused);
    let left = screen.run(&[(left, Point::ORIGIN)], None).1;
    assert_eq!(left, slice::from_ref(&cancel));
    screen.ui.update(cancel, NOW);
    assert_eq!(press(&mut screen, Named::Escape), [Message::Close]);
}

#[test]
fn a_new_profile_needs_an_unused_name() {
    let game = Game::Poe2;
    let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
        return;
    };
    let Some(Effect::Focus(field)) = send(&mut screen.ui, game, Event::NewProfile) else {
        panic!("the field gets the focus");
    };
    for refused in ["", "  ", "Mapping"] {
        send(&mut screen.ui, game, Event::Name(refused.to_owned()));
        let again = send(&mut screen.ui, game, Event::CreateProfile);
        assert_eq!(again, Some(Effect::Focus(field.clone())), "{refused:?}");
    }
    let mut focus = iced::advanced::widget::operation::focusable::focus(field);
    screen.run(&[], Some(&mut focus));
    send(&mut screen.ui, game, Event::Name(" Leveling ".to_owned()));
    let create = press(&mut screen, Named::Enter);
    assert_eq!(create, [message(game, Event::CreateProfile)]);
    // The text field would keep Escape
    let cancel = press(&mut screen, Named::Escape);
    assert_eq!(cancel, [message(game, Event::CancelName)]);

    let long = Event::Name(format!(" Leveling{}and more", " ".repeat(15)));
    send(&mut screen.ui, game, long);
    let created = send(&mut screen.ui, game, Event::CreateProfile);
    let new = Change::NewProfile("Leveling".to_owned());
    assert_eq!(created, Some(change(game, new)));
    assert_eq!(press(&mut screen, Named::Escape), [Message::Close]);
}

#[test]
fn another_filter_waits_for_the_unsaved_edits() {
    let game = Game::Poe1;
    let strict = Change::Filter(filter("Strict.filter"));
    let bossing = Change::SelectProfile("Bossing".to_owned());
    for chosen in [strict, bossing] {
        let mut ui = mapped(game);
        open_filter(&mut ui, game, |filter| filter.modified = true);
        assert_eq!(send(&mut ui, game, Event::Choose(chosen.clone())), None);
        assert_eq!(send(&mut ui, game, Event::CancelSwitch), None);
        assert_eq!(send(&mut ui, game, Event::Choose(chosen.clone())), None);
        let action = FilterAction::Save;
        let save = Command::Filter(FilterRequest { game, action });
        let both = Effect::Commands(vec![save, asked(game, chosen)]);
        let sent = send(&mut ui, game, Event::SaveAndSwitch);
        assert_eq!(sent, Some(both));
    }
}

#[test]
fn a_question_does_not_outlive_the_edits_it_is_about() {
    let game = Game::Poe1;
    let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
        return;
    };
    let edited = |ui: &mut Ui, modified| {
        open_filter(ui, game, |filter| filter.modified = modified);
    };
    edited(&mut screen.ui, true);
    let calm = stops(&mut screen).bounds.len();
    let strict = Change::Filter(filter("Strict.filter"));
    send(&mut screen.ui, game, Event::Choose(strict));
    assert_eq!(stops(&mut screen).bounds.len(), calm + 2, "two answers");
    // Saved in the filter editor, and edited again
    edited(&mut screen.ui, false);
    edited(&mut screen.ui, true);
    assert_eq!(stops(&mut screen).bounds.len(), calm);
}

#[test]
fn a_new_profile_leaves_the_question_behind() {
    let game = Game::Poe1;
    let mut ui = mapped(game);
    open_filter(&mut ui, game, |filter| filter.modified = true);
    let strict = Change::Filter(filter("Strict.filter"));
    assert_eq!(send(&mut ui, game, Event::Choose(strict)), None);
    send(&mut ui, game, Event::NewProfile);
    send(&mut ui, game, Event::Name("Fresh".to_owned()));
    let new = Change::NewProfile("Fresh".to_owned());
    let created = send(&mut ui, game, Event::CreateProfile);
    assert_eq!(created, Some(change(game, new)));
    let action = FilterAction::Save;
    let save = Command::Filter(FilterRequest { game, action });
    let sent = send(&mut ui, game, Event::SaveAndSwitch);
    assert_eq!(sent, Some(Effect::Commands(vec![save])), "no other filter");
}

#[test]
fn choices_that_keep_the_filter_ask_nothing() {
    let game = Game::Poe1;
    let mut state = mapping();
    state.profiles[1].filter = state.chosen.filter.clone();
    let mut ui = window(game, &ready(game, state));
    open_filter(&mut ui, game, |filter| filter.modified = true);
    for chosen in [
        league("Keepers"),
        Change::Filter(filter("Mapping.filter")),
        Change::SelectProfile("Bossing".to_owned()),
    ] {
        let sent = send(&mut ui, game, Event::Choose(chosen.clone()));
        assert_eq!(sent, Some(change(game, chosen)));
    }
}

#[test]
fn a_filter_that_did_not_save_leads_to_the_editor() {
    let game = Game::Poe1;
    let Some(mut screen) = Screen::new(mapped(game), DESKTOP) else {
        return;
    };
    open_filter(&mut screen.ui, game, |filter| {
        filter.modified = true;
        filter.wanted = Wanted::Other;
        filter.notice = Some(Notice::SaveFailed);
    });
    for _ in 0..3 {
        press(&mut screen, Named::Tab);
    }
    let show = press(&mut screen, Named::Enter);
    assert_eq!(show, [message(game, Event::ShowFilter)]);
    send(&mut screen.ui, game, Event::ShowFilter);
    assert_eq!(screen.ui.tab(), Tab::Filter);
}

#[test]
fn an_unusable_file_offers_what_is_safe() {
    let game = Game::Poe1;
    let reload = (Event::Reload, Request::Reload);
    let start_over = (Event::StartOver, Request::StartOver);
    for (why, offers) in [
        (Unusable::Damaged, vec![reload.clone(), start_over]),
        (Unusable::Newer, vec![reload.clone()]),
        (Unusable::Refused, vec![reload]),
    ] {
        let mut settings = SettingsState::default();
        settings.file = FileState::Unusable(why);
        let Some(mut screen) = Screen::new(window(game, &settings), DESKTOP) else {
            return;
        };
        assert_eq!(stops(&mut screen).bounds.len(), offers.len(), "{why:?}");
        for (event, request) in offers {
            press(&mut screen, Named::Tab);
            let sent = press(&mut screen, Named::Enter);
            assert_eq!(sent, [message(game, event.clone())]);
            let effect = send(&mut screen.ui, game, event);
            assert_eq!(effect, Some(Effect::Command(Command::Settings(request))));
        }
    }
}

#[test]
fn a_failed_save_can_be_tried_again() {
    let game = Game::Poe1;
    let mut settings = ready(game, mapping());
    let Some(mut screen) = Screen::new(window(game, &settings), DESKTOP) else {
        return;
    };
    let before = stops(&mut screen).bounds.len();
    settings.save = SaveState::Failed;
    screen.ui.settings(&settings);
    let stops = stops(&mut screen).bounds;
    assert_eq!(stops.len(), before + 1);
    let retry = screen.click(stops.last().unwrap().center());
    assert_eq!(retry, [message(game, Event::Refresh)]);
}
