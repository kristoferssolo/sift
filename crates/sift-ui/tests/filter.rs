//! The filter editor tab: what each control asks for, what that does to the
//! filter, and what stays while other tabs and items show
#![cfg(test)]

pub mod common;

use std::{
    mem,
    time::{Duration, UNIX_EPOCH},
};

use common::{
    NOW, active, check,
    filter::Desk,
    screen::{Screen, assert_nothing_sticks_out},
    sweep::{clicks, filter_messages, points, wheel},
};
use iced::{Event, Point, Size, advanced::Layout, mouse};
use sift_core::{
    filter_editor::{FilterAction, FilterRequest, FilterState, Focus, Notice, Unreadable},
    price_check::Prices,
};
use sift_filter::{Edit, FontSize, LastBase, Setting, Visibility};
use sift_game::Game;
use sift_ui::{
    Message, Ui,
    tabs::{
        Message as TabMessage, Tab,
        filter::{Message as FilterMessage, Paint},
    },
};

const DESKTOP: Size = Size::new(608.0, 1000.0);

/// The filter lines that each of `messages` changes by itself
fn effects(game: Game, messages: &[FilterMessage]) -> Vec<String> {
    let mut desk = Desk::new(game);
    let mut lines = Vec::new();
    for message in messages {
        desk.send(message.clone());
        assert_eq!(desk.view.notice, None, "{message:?}");
        lines.extend(desk.changed_lines());
        desk.send(FilterMessage::Settle);
        desk.request(FilterAction::Undo);
        assert!(!desk.view.modified, "{message:?} is one undo step");
    }
    lines
}

#[track_caller]
fn assert_has(lines: &[String], start: &str) {
    assert!(
        lines.iter().any(|line| line.starts_with(start)),
        "no {start:?} in {lines:#?}"
    );
}

const fn slide(game: Game, rule: sift_filter::BlockId, setting: Setting) -> FilterMessage {
    FilterMessage::Slide {
        game,
        rule,
        setting,
    }
}

fn size(size: u8) -> Setting {
    Setting::FontSize(FontSize::new(size).unwrap())
}

fn remove(desk: &Desk, base: usize) -> Edit {
    let rule = desk.rule();
    Edit::RemoveBase {
        block: rule.id,
        base: rule.bases[base].name.clone(),
        last: LastBase::Refuse,
    }
}

#[test]
fn every_control_edits_what_it_names() {
    for game in [Game::Poe1, Game::Poe2] {
        let mut desk = Desk::new(game);
        desk.send(FilterMessage::ToggleEffects);
        desk.send(FilterMessage::TogglePaint(Paint::Border));
        let bases = desk.rule().bases.clone();
        let Some(mut screen) = Screen::new(desk.ui, DESKTOP) else {
            return;
        };
        // First, as a click opens the lists
        let stepped = [wheel(&mut screen, 1.0), wheel(&mut screen, -1.0)].concat();
        let clicked = clicks(&mut screen);
        let lines = effects(game, &clicked);
        assert_has(&lines, "Hide #");
        assert_has(&lines, "SetFontSize 18");
        let largest = |message: &FilterMessage| matches!(message, FilterMessage::Slide { setting, .. } if *setting == size(45));
        assert!(clicked.iter().any(largest), "the end of the slider");
        assert_has(&lines, "SetBorderColor 0 200 255");
        assert_has(&lines, "SetBorderColor 157 200 255 0");
        for base in &bases {
            let without = lines
                .iter()
                .find(|line| line.starts_with("BaseType") && !line.contains(&base.name));
            assert!(without.is_some(), "no chip takes {} out", base.name);
        }
        for part in Paint::ALL {
            let toggle = FilterMessage::TogglePaint(part);
            assert!(clicked.contains(&toggle), "{part:?}");
        }
        assert!(clicked.contains(&FilterMessage::ToggleEffects));

        let lines = effects(game, &stepped);
        assert_has(&lines, "MinimapIcon 1 Blue Circle");
        assert_has(&lines, "MinimapIcon 1 Blue Hexagon");
        assert_has(&lines, "PlayEffect Green");
        assert_has(&lines, "PlayEffect Brown");
        assert_has(&lines, "PlayAlertSound 16");
        // The tiers above and below get the item's base type
        let own = &bases[0].name;
        let moved = |line: &&String| line.starts_with("BaseType") && line.contains(own);
        assert_eq!(lines.iter().filter(moved).count(), 2, "{lines:#?}");
    }
}

#[test]
fn the_text_and_background_sliders_change_their_own_colour() {
    for (part, line) in [
        (Paint::Text, "SetTextColor 0 248 255"),
        (Paint::Background, "SetBackgroundColor 0 44 60"),
    ] {
        let mut desk = Desk::new(Game::Poe1);
        desk.send(FilterMessage::TogglePaint(part));
        let Some(mut screen) = Screen::new(desk.ui, DESKTOP) else {
            return;
        };
        let clicked = clicks(&mut screen);
        assert_has(&effects(Game::Poe1, &clicked), line);
    }
}

#[test]
fn the_file_bar_offers_only_what_can_be_done() {
    let steps = |desk: Desk| {
        let mut screen = Screen::new(desk.ui, DESKTOP)?;
        let ask = |action| {
            FilterMessage::Send(FilterRequest {
                game: Game::Poe1,
                action,
            })
        };
        let clicked = clicks(&mut screen);
        let actions = [FilterAction::Undo, FilterAction::Redo, FilterAction::Save];
        Some(actions.map(|action| clicked.contains(&ask(action))))
    };
    let mut desk = Desk::new(Game::Poe1);
    let Some(offered) = steps(Desk::new(Game::Poe1)) else {
        return;
    };
    assert_eq!(offered, [false, false, false], "nothing changed yet");
    desk.edit(remove(&desk, 1));
    assert_eq!(steps(desk), Some([true, false, true]));
    let mut desk = Desk::new(Game::Poe1);
    desk.edit(remove(&desk, 1));
    desk.request(FilterAction::Undo);
    assert_eq!(steps(desk), Some([false, true, false]));
}

#[test]
fn a_drag_is_one_edit_and_the_next_one_another() {
    let mut desk = Desk::new(Game::Poe1);
    let rule = desk.rule().id;
    for value in [35, 36, 37] {
        desk.send(slide(Game::Poe1, rule, size(value)));
    }
    desk.send(FilterMessage::Settle);
    desk.send(slide(Game::Poe1, rule, size(43)));
    assert_eq!(desk.changed_lines(), ["SetFontSize 43"]);
    desk.request(FilterAction::Undo);
    assert_eq!(desk.changed_lines(), ["SetFontSize 37"]);
    desk.request(FilterAction::Undo);
    assert!(!desk.view.modified);

    // The wheel and keys never release, so another slider ends the drag
    let color = sift_filter::Color::rgb(1, 2, 3).with_alpha(255);
    desk.send(slide(Game::Poe1, rule, size(20)));
    desk.send(slide(Game::Poe1, rule, Setting::TextColor(color)));
    assert_eq!(desk.changed_lines().len(), 2, "both values stay");
}

#[test]
fn a_drag_goes_on_when_its_first_value_takes_a_notice_away() {
    let mut desk = Desk::new(Game::Poe1);
    desk.view.notice = Some(Notice::SaveFailed);
    desk.publish();
    let ui = mem::replace(&mut desk.ui, Ui::new(Game::Poe1, NOW));
    let Some(mut screen) = Screen::new(ui, DESKTOP) else {
        return;
    };
    let mut places = Vec::new();
    points(Layout::new(&screen.node()), &mut places);
    // The widgets keep their state while the core answers each message
    let mut drive = |event, at| {
        let sent = filter_messages(screen.run(&[(event, at)], None).1);
        mem::swap(&mut screen.ui, &mut desk.ui);
        for message in &sent {
            desk.send(message.clone());
        }
        mem::swap(&mut screen.ui, &mut desk.ui);
        sent
    };
    let left = mouse::Button::Left;
    let press = Event::Mouse(mouse::Event::ButtonPressed(left));
    let is_slide = |sent: &[FilterMessage]| matches!(sent, [FilterMessage::Slide { .. }]);
    let grabbed = places
        .into_iter()
        .find(|at| is_slide(&drive(press.clone(), *at)))
        .expect("a slider");
    let position = Point::new(grabbed.x + 30.0, grabbed.y);
    let moved = Event::Mouse(mouse::Event::CursorMoved { position });
    assert!(is_slide(&drive(moved, position)));
    let release = Event::Mouse(mouse::Event::ButtonReleased(left));
    assert_eq!(drive(release, position), [FilterMessage::Settle]);
}

#[test]
fn a_slider_stays_where_it_was_put_until_the_core_catches_up() {
    let mut desk = Desk::new(Game::Poe1);
    let rule = desk.rule().id;
    // The slider asks for its ends and its middle, except for the value it
    // has: at 10 its range starts there, and the middle is 28
    let Some(mut screen) = Screen::new(Ui::new(Game::Poe1, NOW), DESKTOP) else {
        return;
    };
    let mut smallest = |desk: &mut Desk| {
        mem::swap(&mut screen.ui, &mut desk.ui);
        let clicked = clicks(&mut screen);
        mem::swap(&mut screen.ui, &mut desk.ui);
        let set = |value: &u8| clicked.contains(&slide(Game::Poe1, rule, size(*value)));
        (1..=45).find(set)
    };
    assert_eq!(smallest(&mut desk), Some(18));
    let first = desk.ask(slide(Game::Poe1, rule, size(30))).unwrap();
    let last = desk.ask(slide(Game::Poe1, rule, size(10))).unwrap();
    assert_eq!(smallest(&mut desk), Some(28), "before any answer");
    desk.answer(first);
    assert_eq!(desk.rule().style.font_size, FontSize::new(30).ok());
    assert_eq!(
        smallest(&mut desk),
        Some(28),
        "the answer to an older value"
    );
    desk.answer(last);
    assert_eq!(smallest(&mut desk), Some(28));
    desk.request(FilterAction::Undo);
    assert_eq!(smallest(&mut desk), Some(18), "the core's value again");
}

#[test]
fn a_release_repeats_a_value_the_core_never_got() {
    let mut desk = Desk::new(Game::Poe1);
    let rule = desk.rule().id;
    desk.send(slide(Game::Poe1, rule, size(35)));
    let dropped = desk.ask(slide(Game::Poe1, rule, size(37)));
    let again = desk.ask(FilterMessage::Settle);
    assert_eq!(again, dropped, "the same value of the same drag");
    desk.answer(again.unwrap());
    assert_eq!(desk.changed_lines(), ["SetFontSize 37"]);
    assert_eq!(desk.ask(FilterMessage::Settle), None, "the core has it");
    desk.request(FilterAction::Undo);
    assert!(!desk.view.modified, "still one undo step");
}

#[test]
fn unsaved_edits_survive_tabs_and_items() {
    let mut desk = Desk::new(Game::Poe1);
    let block = desk.rule().id;
    let to = Visibility::Hide;
    desk.edit(Edit::Visibility { block, to });
    let asked = desk.requests.len();
    for tab in [Tab::Price, Tab::Regex, Tab::Filter] {
        let response = desk.ui.update(Message::Open(tab), NOW);
        assert_eq!(response.effect, None, "leaving a tab asks nothing");
    }
    let next = check(2, Game::Poe1, Prices::Loading);
    desk.session.check(next.card.item.clone());
    desk.ui.price_check(&active(next), NOW);
    assert_eq!(desk.ui.tab(), Tab::Price, "a new check shows its price");
    desk.ui.update(Message::Open(Tab::Filter), NOW);
    desk.publish();
    assert!(desk.view.modified);
    assert_eq!(desk.rule().visibility, Visibility::Hide);
    assert_eq!(desk.requests.len(), asked);
    let Some(mut screen) = Screen::new(desk.ui, DESKTOP) else {
        return;
    };
    let save = FilterMessage::Send(FilterRequest {
        game: Game::Poe1,
        action: FilterAction::Save,
    });
    assert!(clicks(&mut screen).contains(&save), "Save still waits");
}

#[test]
fn a_conflict_offers_reload_overwrite_and_going_on() {
    let answers = |saving| {
        let mut desk = Desk::new(Game::Poe1);
        desk.edit(remove(&desk, 1));
        desk.view.notice = Some(Notice::Changed { saving });
        desk.publish();
        let mut screen = Screen::new(desk.ui, DESKTOP)?;
        let clicked = clicks(&mut screen);
        let has = |action| {
            clicked.contains(&FilterMessage::Send(FilterRequest {
                game: Game::Poe1,
                action,
            }))
        };
        Some([
            has(FilterAction::Reload),
            has(FilterAction::Overwrite),
            has(FilterAction::Dismiss),
        ])
    };
    let Some(saving) = answers(true) else {
        return;
    };
    assert_eq!(saving, [true, true, true]);
    assert_eq!(answers(false), Some([true, false, true]));
}

#[test]
fn the_last_base_type_goes_only_with_its_rule() {
    let text = "Show\n\tBaseType == \"Vaal Regalia\"\n\nShow\n";
    let mut desk = Desk::with(Game::Poe1, text);
    desk.edit(remove(&desk, 0));
    assert!(matches!(desk.view.notice, Some(Notice::Refused { .. })));
    assert!(!desk.view.modified, "nothing happened yet");
    let ui = mem::replace(&mut desk.ui, Ui::new(Game::Poe1, NOW));
    let Some(mut screen) = Screen::new(ui, DESKTOP) else {
        return;
    };
    let off = clicks(&mut screen).into_iter().find(|message| {
        let FilterMessage::Send(request) = message else {
            return false;
        };
        let FilterAction::Edit { edit, .. } = &request.action else {
            return false;
        };
        matches!(edit, Edit::RemoveBase { last, .. } if *last == LastBase::CommentOut)
    });
    desk.ui = screen.ui;
    desk.send(off.expect("a button switches the rule off"));
    assert!(desk.session.document().text().starts_with("#Show"));
}

#[test]
fn a_backup_replaces_unsaved_edits_only_after_a_yes() {
    let taken = UNIX_EPOCH + Duration::from_secs(NOW - 600);
    let restore = FilterRequest {
        game: Game::Poe1,
        action: FilterAction::Restore(taken),
    };
    let pick = || FilterMessage::PickBackup(Game::Poe1, taken);
    let mut desk = Desk::new(Game::Poe1);
    desk.view.backups = vec![taken];
    desk.publish();
    assert_eq!(desk.ask(pick()), Some(restore.clone()), "nothing to lose");

    desk.edit(remove(&desk, 1));
    assert_eq!(desk.ask(pick()), None, "asks first");
    let Some(mut screen) = Screen::new(desk.ui, DESKTOP) else {
        return;
    };
    let yes = FilterMessage::Send(restore);
    let clicked = clicks(&mut screen);
    assert!(clicked.contains(&yes) && clicked.contains(&FilterMessage::KeepEdits));
    let keep = Message::Tab(TabMessage::Filter(FilterMessage::KeepEdits));
    screen.ui.update(keep, NOW);
    assert!(!clicks(&mut screen).contains(&yes), "the question is gone");
}

#[test]
fn only_a_shown_change_redraws_and_nothing_ticks() {
    let mut desk = Desk::new(Game::Poe1);
    assert_eq!(desk.ui.next_tick(), None, "no timer");
    assert!(!desk.publish(), "nothing new");
    desk.view.file = "Other.filter".to_owned();
    assert!(desk.publish());
    desk.ui.update(Message::Open(Tab::Price), NOW);
    desk.view.file = "Mapping.filter".to_owned();
    assert!(!desk.publish(), "another tab shows");
}

#[test]
fn every_state_fits_every_window() {
    let sizes = [
        DESKTOP,
        Size::new(520.0, 500.0),
        Size::new(400.0, 800.0),
        Size::new(330.0, 600.0),
    ];
    let states = |game: Game| {
        let ruled = |change: fn(&mut Desk)| {
            let mut desk = Desk::new(game);
            desk.view.backups = vec![UNIX_EPOCH];
            change(&mut desk);
            desk
        };
        let blank = |focus| {
            let mut desk = Desk::new(game);
            desk.view.focus = focus;
            let mut state = FilterState::default();
            state.set(game, desk.view.clone());
            desk.ui.filter(&state, NOW);
            desk
        };
        vec![
            ruled(|desk| {
                desk.send(FilterMessage::ToggleEffects);
                desk.send(FilterMessage::TogglePaint(Paint::Text));
                desk.edit(remove(desk, 0));
            }),
            ruled(|desk| {
                desk.edit(remove(desk, 1));
                desk.view.notice = Some(Notice::Changed { saving: true });
                desk.publish();
            }),
            Desk::with(game, "Minimal\n\tCorrupted True\n"),
            blank(Focus::Unmatched),
            blank(Focus::NoItem),
            blank(Focus::Unreadable(Unreadable::Missing)),
            blank(Focus::Import {
                line: 12,
                file: Some("a-shared-filter-with-a-long-name.filter".to_owned()),
            }),
        ]
    };
    for game in [Game::Poe1, Game::Poe2] {
        for (index, desk) in states(game).into_iter().enumerate() {
            let Some(mut screen) = Screen::new(desk.ui, DESKTOP) else {
                return;
            };
            for size in sizes {
                screen.size = size;
                let node = screen.node();
                let path = format!("{game:?} state {index} {size:?}");
                assert_nothing_sticks_out(Layout::new(&node), &path);
            }
        }
    }
}
