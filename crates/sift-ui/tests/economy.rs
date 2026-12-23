//! The economy tab over audits as the core publishes them
#![cfg(test)]

pub mod common;

use std::{slice, sync::Arc};

use common::{
    NOW,
    audit::{Tester, category, change, orbs, ready},
    keys::{press, stops},
    screen::{Screen, assert_nothing_sticks_out},
};
use iced::{Point, Size, advanced::Layout, keyboard::key::Named};
use sift_core::{
    Command,
    audit::{Direction, GameAudit, Hides, Notice, Request, Status},
    filter_editor::{self, FilterAction, FilterRequest, TierMoves},
};
use sift_filter::BaseMove;
use sift_game::Game;
use sift_ui::{
    Effect, Message, Ui,
    tabs::{Tab, economy::Event},
};

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];
const ORBS: &str = "currency->orbs";
const RAISES: [&str; 2] = ["Orb of Annulment", "Orb of Dominance"];

/// `audit` after its `moved` items went to other tiers
fn applied(moved: &[&str]) -> GameAudit {
    let mut left = orbs();
    left.changes
        .retain(|change| !moved.contains(&change.base.as_str()));
    let went = orbs().changes.into_iter().filter_map(|change| {
        let (from, to) = change.route;
        let base = change.base;
        moved
            .contains(&base.as_str())
            .then_some(BaseMove { from, to, base })
    });
    GameAudit {
        notice: Some(Notice::Applied(moved.len())),
        undo: Some(TierMoves {
            kind: ORBS.to_owned(),
            moves: went.collect(),
        }),
        answered: 1,
        ..ready(vec![left])
    }
}

#[test]
fn raises_start_ticked_and_whatever_lowers_or_hides_does_not() {
    for game in GAMES {
        let mut orbs = orbs();
        orbs.changes.push(change(
            "Odd Orb",
            500.0,
            Direction::Raise,
            Hides::Everything,
        ));
        let mut tester = Tester::new(game, &ready(vec![orbs]));
        let (kind, bases) = tester.apply().unwrap();
        assert_eq!(kind, ORBS);
        assert_eq!(bases, RAISES);
    }
}

#[test]
fn boxes_tick_one_item_a_group_or_everything() {
    let audit = ready(vec![orbs()]);
    let ticked = |events: &[Event]| {
        let mut tester = Tester::new(Game::Poe1, &audit);
        for event in events {
            assert_eq!(tester.send(event.clone()), None);
        }
        tester.apply().map_or(0, |(_, bases)| bases.len())
    };
    let all = |only, on| Event::TickAll { only, on };
    let one = |base: &str, on| {
        let base = base.to_owned();
        Event::Tick { base, on }
    };
    assert_eq!(ticked(&[]), 2);
    assert_eq!(ticked(&[one("Vaal Orb", true)]), 3);
    assert_eq!(ticked(&[one("Orb of Annulment", false)]), 1);
    assert_eq!(ticked(&[all(Some(Direction::Lower), true)]), 5);
    assert_eq!(ticked(&[all(Some(Direction::Raise), false)]), 0);
    assert_eq!(ticked(&[all(None, true)]), 5);
    assert_eq!(ticked(&[all(None, true), all(None, false)]), 0);
}

#[test]
fn a_second_click_on_apply_sends_nothing() {
    let audit = ready(vec![orbs()]);
    let mut tester = Tester::new(Game::Poe1, &audit);
    assert!(tester.apply().is_some());
    assert_eq!(tester.apply(), None);
    // The moves are made, and the new list is on its way
    let busy = GameAudit {
        busy: true,
        status: audit.status,
        ..applied(&RAISES)
    };
    tester.publish(&busy);
    assert_eq!(tester.apply(), None);
    tester.publish(&applied(&RAISES));
    assert_eq!(tester.apply(), None, "nothing is ticked any more");
    tester.tick("Vaal Orb", true);
    assert_eq!(tester.apply().unwrap().1, ["Vaal Orb"]);
}

#[test]
fn choices_survive_other_tabs_other_games_and_new_prices() {
    let essences = category(
        "currency->essence",
        vec![change(
            "Essence of Woe",
            1.0,
            Direction::Lower,
            Hides::Nothing,
        )],
    );
    let list = || vec![orbs(), essences.clone()];
    let mut tester = Tester::new(Game::Poe1, &ready(list()));
    tester.tick("Vaal Orb", true);
    tester.tick("Orb of Annulment", false);
    let expected = ["Orb of Dominance", "Vaal Orb"];
    for message in [
        Message::Open(Tab::Price),
        Message::SelectGame(Game::Poe2),
        Message::SelectGame(Game::Poe1),
        Message::Open(Tab::Economy),
    ] {
        tester.ui.update(message, NOW);
    }
    // New prices reorder the list and lose one ticked change
    let mut newer = orbs();
    newer.changes.reverse();
    tester.publish(&ready(vec![essences.clone(), newer]));
    tester.publish(&GameAudit::default());
    tester.publish(&ready(list()));
    assert_eq!(
        tester.apply().unwrap(),
        (ORBS.to_owned(), expected.map(str::to_owned).into())
    );

    let mut without = orbs();
    without.changes.retain(|change| change.base != "Vaal Orb");
    tester.publish(&ready(vec![without]));
    tester.publish(&ready(list()));
    assert_eq!(
        tester.apply().unwrap().1,
        ["Orb of Dominance"],
        "it starts over"
    );
}

#[test]
fn a_tick_does_not_carry_over_to_a_change_that_does_more() {
    let raise = category(
        ORBS,
        vec![change("Vaal Orb", 200.0, Direction::Raise, Hides::Nothing)],
    );
    let mut tester = Tester::new(Game::Poe1, &ready(vec![raise]));
    tester.tick("Vaal Orb", true);
    let lower = |hides| category(ORBS, vec![change("Vaal Orb", 1.0, Direction::Lower, hides)]);
    tester.publish(&ready(vec![lower(Hides::Nothing)]));
    assert_eq!(tester.apply(), None);
    tester.tick("Vaal Orb", true);
    tester.publish(&ready(vec![lower(Hides::Everything)]));
    assert_eq!(tester.apply(), None, "now it would hide the item");
}

#[test]
fn undo_goes_back_to_its_category_and_ticks() {
    let essences = category(
        "currency->essence",
        vec![change(
            "Essence of Woe",
            1.0,
            Direction::Lower,
            Hides::Nothing,
        )],
    );
    let mut tester = Tester::new(Game::Poe2, &ready(vec![orbs(), essences]));
    assert_eq!(tester.send(Event::Undo), None);
    tester.tick("Vaal Orb", true);
    let (_, bases) = tester.apply().unwrap();
    let moved: Vec<_> = bases.iter().map(String::as_str).collect();
    tester.publish(&applied(&moved));
    tester.send(Event::Category("currency->essence".to_owned()));
    let undo = Command::Audit(Request::Undo(Game::Poe2));
    assert_eq!(tester.send(Event::Undo), Some(Effect::Command(undo)));
    let restored = GameAudit {
        notice: Some(Notice::Restored(3)),
        answered: 2,
        ..ready(vec![orbs()])
    };
    tester.publish(&restored);
    assert_eq!(tester.apply().unwrap().1, bases);
}

#[test]
fn the_first_category_with_changes_shows() {
    let quiet = category("currency->oil", Vec::new());
    let mut tester = Tester::new(Game::Poe1, &ready(vec![quiet.clone(), orbs()]));
    assert_eq!(tester.apply().unwrap().0, ORBS);
    // It stays once chosen, even with nothing left to change
    let done = category(ORBS, Vec::new());
    let other = category("runes", orbs().changes);
    tester.publish(&ready(vec![other.clone(), quiet.clone(), done]));
    assert_eq!(tester.apply(), None);
    tester.publish(&ready(vec![quiet, other]));
    assert_eq!(tester.apply().unwrap().0, "runes");
}

#[test]
fn other_actions_reach_the_core_or_the_filter_tab() {
    let mut tester = Tester::new(Game::Poe1, &GameAudit::default());
    let game = Game::Poe1;
    let retry = Command::Audit(Request::Retry(game));
    assert_eq!(tester.send(Event::Retry), Some(Effect::Command(retry)));
    for (event, action) in [
        (Event::Save, FilterAction::Save),
        (Event::Reload, FilterAction::Reload),
    ] {
        let ask = Command::Filter(FilterRequest { game, action });
        assert_eq!(tester.send(event), Some(Effect::Command(ask)));
    }
    assert_eq!(tester.send(Event::ShowSource), None, "no prices show");
    tester.publish(&ready(vec![orbs()]));
    let link = Effect::OpenLink("https://poe.ninja".to_owned());
    assert_eq!(tester.send(Event::ShowSource), Some(link));
    assert_eq!(tester.send(Event::ShowFilter), None);
    assert_eq!(tester.ui.tab(), Tab::Filter);
}

#[test]
fn only_a_visible_audit_works_and_counts() {
    let mut tester = Tester::new(Game::Poe2, &ready(vec![orbs()]));
    assert_eq!(tester.ui.audit_shown(), Some(Game::Poe2));
    assert_eq!(
        tester.ui.next_tick(),
        Some(NOW + 60),
        "the age of the prices"
    );
    assert!(!tester.publish(&ready(vec![orbs()])), "nothing new");
    tester.ui.update(Message::SelectGame(Game::Poe1), NOW);
    assert_eq!(tester.ui.audit_shown(), Some(Game::Poe1));
    assert_eq!(tester.ui.next_tick(), None);
    tester.ui.update(Message::SelectGame(Game::Poe2), NOW);
    tester.ui.update(Message::Open(Tab::Price), NOW);
    assert_eq!(tester.ui.audit_shown(), None);
    assert!(!tester.publish(&GameAudit::default()));
    tester.ui.update(Message::Open(Tab::Economy), NOW);
    tester.ui.update(Message::Close, NOW);
    assert_eq!(
        (tester.ui.audit_shown(), tester.ui.next_tick()),
        (None, None)
    );
    assert_eq!(Ui::new(Game::Poe1, NOW).audit_shown(), None);
}

/// Every state the tab can show, with the filter file as it goes with it
fn states(game: Game) -> Vec<Ui> {
    let many = |count: u32| {
        let changes = (0..count).map(|index| {
            let direction = if index % 2 == 0 {
                Direction::Raise
            } else {
                Direction::Lower
            };
            let base = format!("An Orb with a Rather Long Name {index}");
            change(&base, 240_000.0, direction, Hides::SingleDrops)
        });
        category(ORBS, changes.collect())
    };
    let status = |status| GameAudit {
        status,
        ..GameAudit::default()
    };
    let mut too_new = category(ORBS, Vec::new());
    too_new.too_new = true;
    let audits = [
        ready(vec![orbs()]),
        ready(vec![many(60)]),
        ready(vec![category(ORBS, Vec::new()), many(1)]),
        ready(vec![too_new]),
        ready(Vec::new()),
        applied(&RAISES),
        GameAudit {
            busy: true,
            ..applied(&RAISES)
        },
        GameAudit {
            notice: Some(Notice::Outdated),
            ..ready(vec![orbs()])
        },
        status(Status::Loading),
        status(Status::Failed),
        status(Status::LeagueEnded),
        status(Status::Stale(NOW - 7200)),
        status(Status::NoFilter),
    ];
    let files = [
        (false, None),
        (true, None),
        (true, Some(filter_editor::Notice::Changed { saving: true })),
    ];
    audits
        .iter()
        .flat_map(|audit| {
            files.clone().map(|(modified, notice)| {
                let mut tester = Tester::new(game, audit);
                tester.file(modified, notice);
                tester.ui
            })
        })
        .collect()
}

#[test]
fn every_state_fits_wide_and_narrow_windows() {
    for game in GAMES {
        for ui in states(game) {
            let Some(mut screen) = Screen::new(ui, Size::new(700.0, 900.0)) else {
                return;
            };
            for (width, height) in [
                (700.0, 900.0),
                (520.0, 700.0),
                (400.0, 600.0),
                (340.0, 360.0),
            ] {
                screen.size = Size::new(width, height);
                let node = screen.node();
                assert_nothing_sticks_out(Layout::new(&node), &format!("{game:?} {width}"));
            }
        }
    }
}

#[test]
fn keys_and_clicks_reach_every_control_in_order() {
    let mut tester = Tester::new(Game::Poe1, &applied(&["Orb of Dominance"]));
    tester.file(true, None);
    let tick = |base: &str, on| {
        let base = base.to_owned();
        Event::Tick { base, on }
    };
    let all = |only, on| Event::TickAll { only, on };
    let expected = [
        Event::ShowSource,
        all(None, true),
        all(Some(Direction::Raise), false),
        tick("Orb of Annulment", false),
        all(Some(Direction::Lower), true),
        tick("Regal Orb", true),
        tick("Vaal Orb", true),
        tick("Orb of Regret", true),
        Event::Apply,
        Event::Undo,
        Event::Save,
    ]
    .map(|event| tester.message(event));
    let Some(mut screen) = Screen::new(tester.ui, Size::new(700.0, 900.0)) else {
        return;
    };
    // The only category has no neighbours, so the keys skip the selector
    for message in expected {
        press(&mut screen, Named::Tab);
        assert_eq!(press(&mut screen, Named::Space), slice::from_ref(&message));
        let stops = stops(&mut screen);
        let bounds = stops.bounds[stops.focused.unwrap()];
        assert_eq!(
            screen.click(bounds.center()),
            slice::from_ref(&message),
            "one message"
        );
        // Its box, or the edge of a button
        let edge = Point::new(bounds.x + 10.0, bounds.center_y());
        assert_eq!(screen.click(edge), [message]);
    }
}

#[test]
fn edits_can_be_saved_and_undone_whatever_the_prices_do() {
    for status in [
        Status::Loading,
        Status::Failed,
        Status::LeagueEnded,
        Status::Stale(NOW - 7200),
    ] {
        let reachable = |modified, audit: &GameAudit| {
            let mut tester = Tester::new(Game::Poe1, audit);
            tester.file(modified, None);
            let wanted = [Event::Undo, Event::Save].map(|event| tester.message(event));
            let mut screen = Screen::new(tester.ui, Size::new(700.0, 900.0))?;
            let count = stops(&mut screen).bounds.len();
            let sent: Vec<_> = (0..count)
                .flat_map(|_| {
                    press(&mut screen, Named::Tab);
                    press(&mut screen, Named::Space)
                })
                .collect();
            Some(wanted.map(|message| sent.contains(&message)))
        };
        let plain = GameAudit {
            status: status.clone(),
            ..GameAudit::default()
        };
        let moved = GameAudit {
            status: status.clone(),
            ..applied(&RAISES)
        };
        let Some(nothing) = reachable(false, &plain) else {
            return;
        };
        assert_eq!(nothing, [false, false], "{status:?}");
        assert_eq!(reachable(true, &plain), Some([false, true]), "{status:?}");
        assert_eq!(reachable(true, &moved), Some([true, true]), "{status:?}");
    }
}

#[test]
fn the_arrow_keys_step_through_the_categories() {
    let kinds = ["a", "b"].map(|kind| category(kind, orbs().changes));
    let tester = Tester::new(Game::Poe2, &ready(kinds.into()));
    let next = tester.message(Event::Category("b".to_owned()));
    let Some(mut screen) = Screen::new(tester.ui, Size::new(700.0, 900.0)) else {
        return;
    };
    for _ in 0..2 {
        press(&mut screen, Named::Tab);
    }
    assert_eq!(press(&mut screen, Named::ArrowDown), [next]);
}

#[test]
fn another_category_starts_at_the_top_and_new_prices_keep_the_place() {
    let changes = |name: &str| {
        let change = |index| {
            let base = format!("{name} {index}");
            change(&base, 200.0, Direction::Raise, Hides::Nothing)
        };
        (0..60).map(change).collect::<Vec<_>>()
    };
    let kinds = || vec![category("a", changes("A")), category("b", changes("B"))];
    let tester = Tester::new(Game::Poe1, &ready(kinds()));
    let select = tester.message(Event::Category("b".to_owned()));
    let Some(mut screen) = Screen::new(tester.ui, Size::new(700.0, 700.0)) else {
        return;
    };
    screen.scroll_down(Point::new(300.0, 400.0), 300.0);
    assert!(screen.scrolled() > 200.0);
    let mut audits = sift_core::audit::AuditState::default();
    let mut newer = ready(kinds());
    if let Status::Ready(list) = &mut newer.status {
        Arc::make_mut(list).fetched_at = NOW;
    }
    *audits.get_mut(Game::Poe1) = newer;
    assert!(screen.ui.audit(&audits, NOW));
    assert!(screen.scrolled() > 200.0);
    screen.ui.update(select, NOW);
    assert!(screen.scrolled() < 1.0);
}
