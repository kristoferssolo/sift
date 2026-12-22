//! The window as a shell drives it: messages in, effects and surfaces out
#![cfg(test)]

pub mod common;

use common::{NOW, active, check, listed};
use sift_core::{
    Command, GameAction,
    price_check::{CheckId, Failure, More, PriceCheckState, Prices, Request, SearchId},
};
use sift_filter::Visibility;
use sift_game::Game;
use sift_platform_api::{InputMode, KeyboardMode};
use sift_trade::TradeQuery;
use sift_ui::{
    Effect, Message, OVERLAY, Ui,
    tabs::{
        Message as TabMessage, Tab,
        price::{ChipFilter, Message as PriceMessage},
    },
};

/// An open window with a check of `game` that has `prices`
fn open(game: Game, prices: Prices) -> Ui {
    let mut ui = Ui::new(game, NOW);
    assert!(ui.price_check(&active(check(1, game, prices)), NOW));
    ui
}

fn send(ui: &mut Ui, message: PriceMessage) -> Option<Effect> {
    let message = Message::Tab(TabMessage::Price(message));
    ui.update(message, NOW).effect
}

/// The query that Search sends
fn searched(ui: &mut Ui) -> TradeQuery {
    let effect = send(ui, PriceMessage::Search);
    let Some(Effect::Command(Command::Prices(Request::Search { check, query }))) = effect else {
        panic!("Search sent {effect:?}");
    };
    assert_eq!(check, CheckId(1));
    query
}

/// The page that Open in Trade opens
fn link(ui: &mut Ui) -> String {
    match send(ui, PriceMessage::OpenTrade) {
        Some(Effect::OpenLink(url)) => url,
        effect => panic!("Open in Trade sent {effect:?}"),
    }
}

fn keyboard(ui: &Ui) -> KeyboardMode {
    let [overlay] = ui.surfaces();
    assert_eq!(overlay.id, OVERLAY);
    assert_eq!(
        overlay.input,
        InputMode::Regions,
        "clicks only on the window"
    );
    overlay.keyboard
}

#[test]
fn a_check_opens_the_window_without_taking_focus() {
    let mut ui = Ui::new(Game::Poe1, NOW);
    assert!(!ui.is_open());
    assert_eq!(keyboard(&ui), KeyboardMode::None);
    assert!(!ui.price_check(&PriceCheckState::Idle, NOW));

    let loading = active(check(1, Game::Poe2, Prices::Loading));
    assert!(ui.price_check(&loading, NOW));
    assert!(ui.is_open());
    assert_eq!(
        keyboard(&ui),
        KeyboardMode::OnDemand,
        "keys only on request"
    );
    assert_eq!(ui.theme().game(), Game::Poe2, "the item's game");
    assert!(!ui.price_check(&loading, NOW), "nothing new, no redraw");
    assert!(ui.price_check(&active(check(1, Game::Poe2, listed())), NOW));
    assert_eq!(keyboard(&ui), KeyboardMode::OnDemand);
}

#[test]
fn a_closed_window_stays_closed_until_the_next_check() {
    let mut ui = open(Game::Poe1, Prices::Loading);
    ui.update(Message::Close, NOW);
    assert!(!ui.is_open());
    assert_eq!(keyboard(&ui), KeyboardMode::None);
    let late = active(check(1, Game::Poe1, listed()));
    assert!(!ui.price_check(&late, NOW), "late prices do not open it");
    assert!(!ui.is_open());
    assert!(ui.price_check(&active(check(2, Game::Poe1, Prices::Loading)), NOW));
    assert!(ui.is_open());
}

#[test]
fn tabs_switch_and_keep_their_state() {
    let mut ui = open(Game::Poe1, listed());
    let start = searched(&mut ui);
    send(
        &mut ui,
        PriceMessage::ToggleChip(CheckId(1), ChipFilter::Base),
    );
    for tab in Tab::ALL {
        let response = ui.update(Message::Open(*tab), NOW);
        assert_eq!(response.effect, None);
        assert_eq!(ui.tab(), *tab);
    }
    ui.update(Message::Open(Tab::Price), NOW);
    assert_ne!(searched(&mut ui), start, "the chip is still switched");

    ui.update(Message::Open(Tab::Regex), NOW);
    ui.price_check(&active(check(1, Game::Poe1, Prices::Loading)), NOW);
    assert_eq!(ui.tab(), Tab::Regex, "new prices leave the tab open");
    ui.price_check(&active(check(2, Game::Poe1, Prices::Loading)), NOW);
    assert_eq!(ui.tab(), Tab::Price, "a new check shows its item");
}

#[test]
fn the_verdict_leads_to_the_filter_editor() {
    let mut ui = open(Game::Poe1, listed());
    assert_eq!(send(&mut ui, PriceMessage::EditRule), None);
    assert_eq!(ui.tab(), Tab::Filter);
}

#[test]
fn a_saved_filter_corrects_the_shown_verdict() {
    let mut check = check(1, Game::Poe1, listed());
    let mut ui = Ui::new(Game::Poe1, NOW);
    ui.price_check(&active(check.clone()), NOW);
    send(
        &mut ui,
        PriceMessage::ToggleChip(CheckId(1), ChipFilter::Base),
    );
    let query = searched(&mut ui);
    check.card.verdict = Some(Visibility::Hide);
    assert!(ui.price_check(&active(check), NOW), "a new verdict redraws");
    assert_eq!(searched(&mut ui), query, "the user's changes stay");
}

#[test]
fn selecting_a_game_tells_the_core_and_themes_the_window() {
    let mut ui = open(Game::Poe1, listed());
    let response = ui.update(Message::SelectGame(Game::Poe2), NOW);
    let command = Command::SelectGame(Game::Poe2);
    assert_eq!(response.effect, Some(Effect::Command(command)));
    assert_eq!(ui.theme().game(), Game::Poe2);
    assert_eq!(ui.next_tick(), None, "the other game has no check to count");
    assert!(!ui.select_game(Game::Poe2), "the core's answer is no news");
    assert!(ui.select_game(Game::Poe1));
    assert!(ui.next_tick().is_some());
}

#[test]
fn chips_change_the_search_only_when_it_runs() {
    for game in [Game::Poe1, Game::Poe2] {
        let mut ui = open(game, listed());
        let start = searched(&mut ui);
        let chip = send(
            &mut ui,
            PriceMessage::ToggleChip(CheckId(1), ChipFilter::Base),
        );
        assert_eq!(chip, None, "a chip sends nothing by itself");
        let without_base = searched(&mut ui);
        assert_ne!(without_base.to_body(), start.to_body(), "{game:?}");
        send(
            &mut ui,
            PriceMessage::ToggleChip(CheckId(1), ChipFilter::Base),
        );
        assert_eq!(searched(&mut ui), start, "{game:?}");
    }
}

#[test]
fn open_in_trade_links_to_the_search_the_controls_show() {
    for (game, prefix) in [
        (
            Game::Poe1,
            "https://www.pathofexile.com/trade/search/Standard?q=",
        ),
        (
            Game::Poe2,
            "https://www.pathofexile.com/trade2/search/poe2/Standard?q=",
        ),
    ] {
        let mut ui = open(game, listed());
        let start = link(&mut ui);
        assert!(start.starts_with(prefix), "{start}");
        send(
            &mut ui,
            PriceMessage::ToggleChip(CheckId(1), ChipFilter::Base),
        );
        assert_ne!(link(&mut ui), start, "the link follows the chips");
    }
}

#[test]
fn whisper_is_one_action_per_click() {
    let mut ui = open(Game::Poe1, listed());
    let Prices::Listed(results) = listed() else {
        panic!("listed returns listings");
    };
    let [first, _, buyout, ..] = results.listings.as_slice() else {
        panic!("too few listings");
    };
    let whisper = first.whisper.clone().unwrap();
    let click = PriceMessage::Whisper(first.id.clone());
    let action = Command::Game(GameAction::Whisper(whisper));
    assert_eq!(send(&mut ui, click), Some(Effect::Command(action)));
    let click = PriceMessage::Whisper(buyout.id.clone());
    assert_eq!(send(&mut ui, click), None, "no message to send");
}

#[test]
fn more_listings_are_asked_for_by_their_search() {
    let mut ui = open(Game::Poe1, listed());
    let request = Command::Prices(Request::More(SearchId(1)));
    let effect = send(&mut ui, PriceMessage::More);
    assert_eq!(effect, Some(Effect::Command(request)));
}

#[test]
fn timers_run_only_while_something_counts() {
    let minute = Some(NOW + 60);
    let ui = open(Game::Poe1, Prices::Loading);
    assert_eq!(ui.next_tick(), None, "nothing to count yet");

    // The youngest listing is an hour old and ages by the hour
    let mut ui = open(Game::Poe1, listed());
    assert_eq!(ui.next_tick(), Some(NOW + 3600));
    ui.tick(NOW + 3600);
    assert_eq!(ui.next_tick(), Some(NOW + 7200));

    let limited = Failure::RateLimited { until: NOW + 30 };
    let mut ui = open(Game::Poe2, Prices::Failed(limited));
    assert_eq!(ui.next_tick(), Some(NOW + 1), "a countdown in seconds");
    ui.update(Message::Open(Tab::Settings), NOW);
    assert_eq!(ui.next_tick(), None, "another tab shows");
    ui.update(Message::Open(Tab::Price), NOW);
    assert!(ui.next_tick().is_some());
    ui.update(Message::Close, NOW);
    assert_eq!(ui.next_tick(), None, "the window is hidden");
    let mut ui = open(Game::Poe2, Prices::Failed(limited));
    ui.tick(NOW + 30);
    assert_eq!(ui.next_tick(), None, "the countdown is over");

    let Prices::Listed(mut results) = listed() else {
        panic!("listed returns listings");
    };
    results.more = More::Failed(Failure::RateLimited { until: NOW + 600 });
    let ui = open(Game::Poe1, Prices::Listed(results));
    assert_eq!(ui.next_tick(), minute, "a long wait counts minutes");
}
