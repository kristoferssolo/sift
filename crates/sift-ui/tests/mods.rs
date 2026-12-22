//! The mod filters of the price check: what an edit changes, what the
//! search then asks for, and what the user sees until it runs
#![cfg(test)]

pub mod common;

use common::{NOW, active, check, listed, screen::Screen};
use iced::{
    Event, Point, Size,
    keyboard::{self, Key, Location, Modifiers, key::Named, key::Physical},
    mouse,
};
use sift_core::{
    Command,
    price_check::{CheckId, PriceCheck, Prices, Request, SearchId},
};
use sift_game::Game;
use sift_trade::{Range, TradeQuery, UnmatchedStat};
use sift_ui::{
    Effect, Message, Ui,
    tabs::{
        Message as TabMessage,
        price::{ChipFilter, Message as PriceMessage, ModChange, Side},
    },
};

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];

fn show(ui: &mut Ui, check: PriceCheck) {
    ui.price_check(&active(check), NOW);
}

/// An open window with check 1 of `game` that has listings
fn open(game: Game) -> Ui {
    let mut ui = Ui::new(game, NOW);
    show(&mut ui, check(1, game, listed()));
    ui
}

fn send(ui: &mut Ui, message: PriceMessage) -> Option<Effect> {
    let message = Message::Tab(TabMessage::Price(message));
    ui.update(message, NOW).effect
}

/// Edit the mod at `index` of the check with `id`
fn edit_of(ui: &mut Ui, id: u64, index: usize, change: ModChange) {
    let message = PriceMessage::Mod {
        check: CheckId(id),
        index,
        change,
    };
    assert_eq!(send(ui, message), None, "an edit sends nothing by itself");
}

fn edit(ui: &mut Ui, index: usize, change: ModChange) {
    edit_of(ui, 1, index, change);
}

fn typed(side: Side, text: &str) -> ModChange {
    ModChange::Type(side, text.to_owned())
}

/// The query in the effect of Search
fn query_of(effect: Option<Effect>) -> TradeQuery {
    match effect {
        Some(Effect::Command(Command::Prices(Request::Search { query, .. }))) => query,
        effect => panic!("Search sent {effect:?}"),
    }
}

fn searched(ui: &mut Ui) -> TradeQuery {
    query_of(send(ui, PriceMessage::Search))
}

/// Whether scrolling to the end fetches more, which only current listings do
fn fetches_more(ui: &mut Ui) -> bool {
    let to = |ui: &mut Ui, offset, near_end| send(ui, PriceMessage::Scrolled { offset, near_end });
    to(ui, 0.0, false);
    let effect = to(ui, 80.0, true);
    assert!(matches!(
        effect,
        None | Some(Effect::Command(Command::Prices(Request::More(_))))
    ));
    effect.is_some()
}

#[test]
fn the_search_sends_exactly_the_mods_that_show() {
    // Mod 0 with both bounds, mod 1 switched, the rest as they were
    let expected = [
        (
            Game::Poe1,
            r#"{"disabled":false,"id":"explicit.stat_4015621042","value":{"max":60,"min":-3.5}},{"disabled":true,"id":"explicit.stat_4052037485","value":{"min":27}},{"disabled":false,"id":"explicit.stat_3299347043","value":{"min":19}},"#,
        ),
        (
            Game::Poe2,
            r#"{"disabled":false,"id":"rune.stat_3523867985","value":{"max":60,"min":-3.5}},{"disabled":true,"id":"explicit.stat_1062208444","value":{"min":129}},{"disabled":false,"id":"explicit.stat_3484657501","value":{"min":63}},"#,
        ),
    ];
    for (game, filters) in expected {
        let mut ui = open(game);
        let start = searched(&mut ui);
        edit(&mut ui, 1, ModChange::Toggle);
        edit(&mut ui, 0, typed(Side::Min, "-3,5"));
        edit(&mut ui, 0, typed(Side::Max, "60"));
        let mut changed = searched(&mut ui);
        let body = changed.to_body().unwrap();
        assert!(body.contains(filters), "{body}");

        changed.stats[..2].clone_from_slice(&start.stats[..2]);
        assert_eq!(changed, start, "nothing else changed");
    }
}

#[test]
fn emptied_bounds_are_open() {
    for game in GAMES {
        let mut ui = open(game);
        edit(&mut ui, 0, typed(Side::Min, ""));
        let query = searched(&mut ui);
        assert_eq!(query.stats[0].range, Range::default());
        assert!(query.stats[0].enabled);
    }
}

#[test]
fn neither_button_runs_while_a_used_mod_has_no_range() {
    for (side, text) in [(Side::Max, "1"), (Side::Min, "-")] {
        let mut ui = open(Game::Poe1);
        edit(&mut ui, 0, typed(Side::Min, "5"));
        edit(&mut ui, 0, typed(side, text));
        assert_eq!(send(&mut ui, PriceMessage::Search), None);
        assert_eq!(send(&mut ui, PriceMessage::OpenTrade), None);
        assert!(!fetches_more(&mut ui));
        edit(&mut ui, 0, ModChange::Toggle);
        assert!(!searched(&mut ui).stats[0].enabled, "runs without the mod");
        assert!(send(&mut ui, PriceMessage::OpenTrade).is_some());
    }
}

#[test]
fn open_in_trade_follows_the_mods() {
    for game in GAMES {
        let mut ui = open(game);
        let start = send(&mut ui, PriceMessage::OpenTrade);
        edit(&mut ui, 1, ModChange::Step(Side::Min, 1));
        let stepped = send(&mut ui, PriceMessage::OpenTrade);
        assert!(matches!(stepped, Some(Effect::OpenLink(_))));
        assert_ne!(stepped, start);
        edit(&mut ui, 1, ModChange::Step(Side::Min, -1));
        assert_eq!(send(&mut ui, PriceMessage::OpenTrade), start);
    }
}

#[test]
fn listings_are_current_only_for_the_search_that_shows() {
    let mut ui = open(Game::Poe1);
    assert!(fetches_more(&mut ui));

    edit(&mut ui, 0, ModChange::Toggle);
    assert!(!fetches_more(&mut ui), "the listings are out of date");
    let query = searched(&mut ui);
    let answer = |search, prices, query: &TradeQuery| PriceCheck {
        id: CheckId(1),
        search: SearchId(search),
        searched: query.clone(),
        ..check(1, Game::Poe1, prices)
    };
    show(&mut ui, answer(2, Prices::Loading, &query));
    show(&mut ui, answer(2, listed(), &query));
    assert!(fetches_more(&mut ui), "the search for it arrived");

    show(&mut ui, answer(3, Prices::Loading, &query));
    edit(&mut ui, 0, ModChange::Toggle);
    show(&mut ui, answer(3, listed(), &query));
    assert!(!fetches_more(&mut ui), "edited while the search ran");
}

#[test]
fn the_next_item_starts_from_its_own_defaults() {
    for game in GAMES {
        let fresh = searched(&mut open(game));
        let mut ui = open(game);
        edit(&mut ui, 0, ModChange::Focus(Side::Min));
        edit(&mut ui, 0, typed(Side::Min, "3"));
        edit(&mut ui, 1, ModChange::Toggle);
        show(&mut ui, check(2, game, listed()));
        assert_eq!(searched(&mut ui), fresh);

        // Edits made in the moment the new item arrived name the old one
        edit(&mut ui, 0, ModChange::Cancel);
        edit(&mut ui, 0, typed(Side::Min, "4"));
        edit(&mut ui, 0, ModChange::Toggle);
        send(
            &mut ui,
            PriceMessage::ToggleChip(CheckId(1), ChipFilter::Base),
        );
        assert_eq!(searched(&mut ui), fresh);
        edit_of(&mut ui, 2, 0, ModChange::Toggle);
        assert_ne!(searched(&mut ui), fresh);
    }
}

fn key(key: Key, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        text: text.map(Into::into),
        repeat: false,
    })
}

fn named(name: Named) -> Event {
    key(Key::Named(name), None)
}

/// The whole flow on the real window: mouse into a field, type, search, walk
/// on by keyboard, undo and close
#[test]
fn mods_are_edited_with_mouse_and_keyboard() {
    let Some(mut screen) = Screen::new(open(Game::Poe1), Size::new(1280.0, 1000.0)) else {
        return;
    };
    let away = Point::new(1200.0, 900.0);
    let start = searched(&mut screen.ui);
    let press = |character: &'static str| key(Key::Character(character.into()), Some(character));
    let search = |screen: &mut Screen| {
        let effects = screen.drive(named(Named::Enter), away);
        query_of(effects.into_iter().next())
    };

    for event in [press("9"), named(Named::Space), named(Named::ArrowUp)] {
        assert_eq!(screen.drive(event, away), [], "nothing has the keyboard");
    }
    assert_eq!(searched(&mut screen.ui), start);

    let fields = screen.fields();
    let rolls = |query: &TradeQuery| {
        let stats = query.stats.iter();
        stats.filter(|stat| stat.value.is_some()).count()
    };
    assert!(
        rolls(&start) < start.stats.len(),
        "an influence has no roll"
    );
    assert_eq!(fields.len(), 2 * rolls(&start), "a min and max each");
    let click = |screen: &mut Screen, point| {
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            assert_eq!(screen.drive(Event::Mouse(event), point), []);
        }
    };
    // On the text of the first mod, left of its fields
    let text = Point::new(fields[0].x - 80.0, fields[0].center_y());
    click(&mut screen, text);
    let toggled = searched(&mut screen.ui);
    assert_eq!(toggled.stats[0].enabled, !start.stats[0].enabled);

    click(&mut screen, fields[0].center());
    for digit in ["1", "2"] {
        screen.drive(press(digit), away);
    }
    screen.drive(named(Named::ArrowUp), away);
    let query = search(&mut screen);
    assert_eq!(query.stats[0].range.min, Some(13.0), "replaced and stepped");
    assert!(query.stats[0].enabled, "a bound turns its mod on");

    // On to the max, whose edit Escape undoes
    screen.drive(named(Named::Tab), away);
    screen.drive(press("5"), away);
    assert_eq!(screen.drive(named(Named::Enter), away), [], "min above max");
    screen.drive(named(Named::Escape), away);
    assert!(screen.ui.is_open());
    assert_eq!(search(&mut screen), query);

    // On to the next mod, which Space toggles
    screen.drive(named(Named::Tab), away);
    screen.drive(named(Named::Space), away);
    let next = search(&mut screen);
    assert_eq!(next.stats[1].enabled, !query.stats[1].enabled);
    screen.drive(named(Named::Escape), away);
    assert!(!screen.ui.is_open(), "nothing to undo, so Escape closes");
}

/// A mod the search ignores shows between the others and has no controls
#[test]
fn mods_that_cannot_be_searched_have_nothing_to_click() {
    let mut ignoring = check(1, Game::Poe1, listed());
    let ignored = ignoring.card.query.stats.remove(1);
    ignoring.card.query.unmatched = vec![UnmatchedStat {
        text: ignored.text,
        position: 1,
    }];
    let mut ui = Ui::new(Game::Poe1, NOW);
    show(&mut ui, ignoring);
    let start = searched(&mut ui);
    let Some(mut screen) = Screen::new(ui, Size::new(1280.0, 1000.0)) else {
        return;
    };
    let fields = screen.fields();
    let [first, second] = [fields[0], fields[2]];
    let between = f32::midpoint(first.center_y(), second.center_y());
    for x in [first.x - 80.0, first.center_x()] {
        assert_eq!(screen.click(Point::new(x, between)), []);
    }
    assert_eq!(searched(&mut screen.ui), start);
}
