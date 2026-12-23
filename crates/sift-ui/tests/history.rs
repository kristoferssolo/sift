//! The history tab, and past checks opened again in the price tab
#![cfg(test)]

pub mod common;

use std::{slice, time::Instant};

use common::{
    NOW, active, check,
    history::{many, message, past, ready, send, window},
    keys::{press, stops},
    listed,
    screen::{Screen, assert_nothing_sticks_out},
};
use iced::{
    Event as Input, Point, Size,
    advanced::{Layout, widget::Id},
    keyboard::key::Named,
    window as shell,
};
use sift_core::{
    Command,
    history::{Checks, EntryId, HistoryState, Problem, Request},
    price_check::{CheckId, PriceCheck, Prices, Reopened, ShownPrice},
};
use sift_game::Game;
use sift_ui::{
    Effect, Message, Ui,
    tabs::{Message as TabMessage, Tab, history::Event, price::Message as PriceMessage},
};

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];
const DESKTOP: Size = Size::new(700.0, 900.0);
/// In the list, below its first day
const LIST: Point = Point::new(300.0, 600.0);

/// A past check opened again, without prices of now
fn reopened(id: u64, game: Game) -> PriceCheck {
    let price = ShownPrice {
        amount: 32.0,
        currency: "chaos".to_owned(),
        estimated: false,
    };
    PriceCheck {
        estimate: None,
        reopened: Some(Reopened {
            price: Some(price),
            at: NOW - 7200,
        }),
        ..check(id, game, Prices::Unsearched)
    }
}

fn open(entry: i64, over: u64) -> Effect {
    Effect::Command(Command::History(Request::Open {
        entry: EntryId(entry),
        over: Some(CheckId(over)),
    }))
}

#[test]
fn a_row_opens_by_click_and_by_key() {
    for game in GAMES {
        let ui = window(game, &ready(game, many(3)));
        let Some(mut screen) = Screen::new(ui, DESKTOP) else {
            return;
        };
        // The search field, then the rows
        for _ in 0..3 {
            assert_eq!(press(&mut screen, Named::Tab), []);
        }
        let second = message(game, Event::Open(EntryId(2)));
        for key in [Named::Enter, Named::Space] {
            assert_eq!(press(&mut screen, key), slice::from_ref(&second));
        }
        let stops = stops(&mut screen);
        assert_eq!(stops.bounds.len(), 4);
        let row = stops.bounds[stops.focused.unwrap()];
        assert_eq!(
            screen.click(row.center()),
            slice::from_ref(&second),
            "one message"
        );
        assert_eq!(screen.ui.update(second, NOW).effect, Some(open(2, 1)));
        assert_eq!(screen.ui.tab(), Tab::History, "until the item arrives");
        press(&mut screen, Named::ArrowDown);
        let third = message(game, Event::Open(EntryId(1)));
        assert_eq!(press(&mut screen, Named::Enter), [third]);
        assert_eq!(press(&mut screen, Named::Escape), [Message::Close]);
    }
}

#[test]
fn an_item_that_cannot_open_is_no_button() {
    let mut checks = many(2);
    checks[0].unreadable = true;
    let ui = window(Game::Poe1, &ready(Game::Poe1, checks));
    let Some(mut screen) = Screen::new(ui, DESKTOP) else {
        return;
    };
    for _ in 0..2 {
        press(&mut screen, Named::Tab);
    }
    let last = message(Game::Poe1, Event::Open(EntryId(1)));
    assert_eq!(press(&mut screen, Named::Enter), [last], "skips the first");
    let row = stops(&mut screen).bounds[1];
    let above = Point::new(row.center_x(), row.y - row.height / 2.0);
    assert_eq!(screen.click(above), []);
}

#[test]
fn showing_the_tab_reads_the_checks_again_and_shows_the_open_one() {
    let game = Game::Poe1;
    let mut state = ready(game, many(60));
    state.current = Some((CheckId(1), EntryId(20)));
    let ui = window(game, &state);
    let Some(mut screen) = Screen::new(ui, DESKTOP) else {
        return;
    };
    let redraw = Input::Window(shell::Event::RedrawRequested(Instant::now()));
    let events = [(redraw, Point::ORIGIN)];
    let shown = screen.run(&events, None).1;
    let expected = [Event::Refresh, Event::Shown].map(|event| message(game, event));
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(expected.iter().all(|message| shown.contains(message)));
    assert_eq!(screen.run(&events, None).1, [], "once");
    let refresh = Effect::Command(Command::History(Request::Refresh));
    let effects = shown.into_iter().map(|it| screen.ui.update(it, NOW).effect);
    let effects: Vec<_> = effects.flatten().collect();
    assert!(effects.contains(&refresh) && effects.contains(&Effect::Reveal));
    let same = send(&mut screen.ui, game, Event::Open(EntryId(20)));
    assert_eq!((same, screen.ui.tab()), (None, Tab::Price));
}

#[test]
fn search_and_scroll_position_follow_the_list() {
    let game = Game::Poe1;
    let mut poe1 = ready(game, many(60));
    let Checks::Ready(poe2) = ready(Game::Poe2, many(60)).checks(Game::Poe2).clone() else {
        panic!("the checks are ready");
    };
    poe1.set_checks(Game::Poe2, Checks::Ready(poe2));
    let Some(mut screen) = Screen::new(window(game, &poe1), DESKTOP) else {
        return;
    };
    let rows = |screen: &mut Screen| stops(screen).bounds.len() - 1;
    assert_eq!(rows(&mut screen), 60);
    screen.scroll_down(LIST, 200.0);
    assert!(screen.scrolled() > 100.0);
    screen.ui.tick(NOW + 60);
    assert!(screen.scrolled() > 100.0, "a later time keeps the place");
    let mut priced = poe1.clone();
    let mut checks = many(60);
    checks[0].price = None;
    priced.set_checks(game, Checks::Ready(checks.into()));
    assert!(screen.ui.history(&priced, NOW + 60));
    assert!(screen.scrolled() > 100.0, "so does a late price");
    send(
        &mut screen.ui,
        game,
        Event::Search("prismatic 1".to_owned()),
    );
    assert!(screen.scrolled() < 1.0, "other rows start at the top");
    let found = rows(&mut screen);
    assert!((1..60).contains(&found), "{found}");

    // Tabs and games keep the search text
    for message in [
        Message::Open(Tab::Price),
        Message::SelectGame(Game::Poe2),
        Message::Open(Tab::History),
    ] {
        screen.ui.update(message, NOW);
    }
    assert_eq!(rows(&mut screen), 60, "the other game has its own");
    screen.scroll_down(LIST, 200.0);
    screen.ui.update(Message::SelectGame(game), NOW);
    assert!(screen.scrolled() < 1.0);
    assert_eq!(rows(&mut screen), found);
    let focus = send(&mut screen.ui, game, Event::ClearSearch);
    assert_eq!(focus, Some(Effect::Focus(Id::new("history-search"))));
    assert_eq!(rows(&mut screen), 60);
}

#[test]
fn a_reopened_item_asks_the_trade_site_only_when_searched() {
    let mut ui = window(Game::Poe1, &ready(Game::Poe1, many(3)));
    assert!(ui.price_check(&active(reopened(2, Game::Poe1)), NOW));
    assert_eq!(ui.tab(), Tab::Price);
    // Only the age of the saved price counts
    assert_eq!(ui.next_tick(), Some(NOW + 3600));
    let price = |message| Message::Tab(TabMessage::Price(message));
    let back = ui.update(price(PriceMessage::History), NOW);
    assert_eq!((back.effect, ui.tab()), (None, Tab::History));
    ui.update(Message::Open(Tab::Price), NOW);
    let search = ui.update(price(PriceMessage::Search), NOW).effect;
    let Some(Effect::Command(Command::Prices(_))) = search else {
        panic!("Search sent {search:?}");
    };

    ui.update(Message::Close, NOW);
    let late = active(reopened(3, Game::Poe1));
    assert!(!ui.price_check(&late, NOW), "a click does not undo Close");
    assert!(!ui.is_open());
}

#[test]
fn a_reopened_item_leads_back_by_key() {
    let mut ui = Ui::new(Game::Poe1, NOW);
    ui.price_check(&active(check(1, Game::Poe1, listed())), NOW);
    ui.price_check(&active(reopened(2, Game::Poe1)), NOW);
    let Some(mut screen) = Screen::new(ui, DESKTOP) else {
        return;
    };
    press(&mut screen, Named::Tab);
    let back = Message::Tab(TabMessage::Price(PriceMessage::History));
    assert_eq!(press(&mut screen, Named::Enter), [back], "not a search");
}

#[test]
fn only_the_shown_list_redraws() {
    let mut ui = window(Game::Poe1, &ready(Game::Poe1, many(3)));
    let more = ready(Game::Poe1, many(4));
    assert!(ui.history(&more, NOW));
    assert!(!ui.history(&more, NOW), "nothing new");
    assert_eq!(ui.next_tick(), Some(NOW + 60), "for the ages");
    ui.update(Message::Open(Tab::Settings), NOW);
    assert!(!ui.history(&ready(Game::Poe1, many(5)), NOW));
    assert_eq!(ui.next_tick(), None);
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
    let mut fits = |ui: Ui, state: &str| {
        screen.ui = ui;
        for size in sizes {
            screen.size = size;
            let node = screen.node();
            assert_nothing_sticks_out(Layout::new(&node), &format!("{state} {size:?}"));
        }
    };
    for game in GAMES {
        let mut long = past(1, &"Unbroken".repeat(20), 90);
        long.base = Some("A base type with a name that takes several lines".to_owned());
        long.price = Some(ShownPrice {
            amount: 123_456.78,
            currency: "orb-of-transmutation-shard".to_owned(),
            estimated: false,
        });
        let mut state = ready(game, vec![long]);
        fits(window(game, &state), "long");
        state.problem = Some(Problem::NotSaved);
        fits(window(game, &state), "problem");
        let mut none = window(game, &state);
        send(&mut none, game, Event::Search("nothing like it".to_owned()));
        fits(none, "no matches");
        fits(window(game, &ready(game, Vec::new())), "empty");
        fits(window(game, &HistoryState::default()), "loading");
        state.set_checks(game, Checks::Failed);
        fits(window(game, &state), "failed");
        let mut ui = Ui::new(game, NOW);
        ui.price_check(&active(reopened(2, game)), NOW);
        fits(ui, "reopened");
    }
}
