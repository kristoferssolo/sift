//! New content starts at its top, and the same content stays where it was
#![cfg(test)]

pub mod common;

use std::mem;

use common::{NOW, active, check, filter::Desk, listed, screen::Screen};
use iced::{Point, Size};
use sift_core::{
    filter_editor::FilterState,
    price_check::{Prices, SearchId},
};
use sift_filter::{Edit, FontSize, LastBase, Setting};
use sift_game::Game;
use sift_ui::{Message, Ui, tabs::Tab};

/// Too low for the price tab, so that all of it scrolls
const LOW: Size = Size::new(608.0, 420.0);
const TALL: Size = Size::new(608.0, 1000.0);

/// The listings of check 1 in a window of `size`
fn priced(size: Size) -> Option<Screen> {
    let mut ui = Ui::new(Game::Poe1, NOW);
    ui.price_check(&active(check(1, Game::Poe1, listed())), NOW);
    Screen::new(ui, size)
}

/// Scroll down at `point`, which has to work
#[track_caller]
fn scroll(screen: &mut Screen, point: Point) {
    screen.scroll_down(point, 60.0);
    assert!(screen.scrolled() > 30.0, "{}", screen.scrolled());
}

#[test]
fn a_new_item_starts_at_the_top_of_the_price_tab() {
    let Some(mut screen) = priced(LOW) else {
        return;
    };
    scroll(&mut screen, Point::new(300.0, 150.0));
    let next = check(2, Game::Poe1, listed());
    screen.ui.price_check(&active(next), NOW);
    assert!(screen.scrolled() < 1.0, "{}", screen.scrolled());
}

#[test]
fn new_listings_start_at_their_top_and_more_of_them_do_not_move() {
    let Some(mut screen) = priced(TALL) else {
        return;
    };
    let listings = screen.listings().center();
    scroll(&mut screen, listings);
    let before = screen.scrolled();
    let mut same = check(1, Game::Poe1, listed());
    if let Prices::Listed(results) = &mut same.prices {
        results.listings.extend(results.listings.clone());
    }
    screen.ui.price_check(&active(same), NOW);
    assert!((screen.scrolled() - before).abs() < 1.0, "more listings");

    // The window need not have drawn the loading state in between
    let mut again = check(1, Game::Poe1, listed());
    again.search = SearchId(2);
    screen.ui.price_check(&active(again), NOW);
    assert!(screen.scrolled() < 1.0, "{}", screen.scrolled());
}

#[test]
fn the_other_game_starts_at_the_top_of_the_filter_tab() {
    let (mut poe1, poe2) = (Desk::new(Game::Poe1), Desk::new(Game::Poe2));
    let mut filters = FilterState::default();
    filters.set(Game::Poe1, Some(poe1.view.clone()));
    filters.set(Game::Poe2, Some(poe2.view));
    let other = check(2, Game::Poe2, Prices::Loading);
    poe1.ui.price_check(&active(other), NOW);
    poe1.ui.filter(&filters, NOW);
    poe1.ui.update(Message::Open(Tab::Filter), NOW);
    let Some(mut screen) = Screen::new(poe1.ui, LOW) else {
        return;
    };
    scroll(&mut screen, Point::new(300.0, 300.0));
    screen.ui.update(Message::SelectGame(Game::Poe1), NOW);
    assert!(screen.scrolled() < 1.0, "{}", screen.scrolled());
}

#[test]
fn another_rule_starts_at_the_top_and_an_edited_one_stays() {
    let mut desk = Desk::new(Game::Poe1);
    let Some(mut screen) = Screen::new(Ui::new(Game::Poe1, NOW), LOW) else {
        return;
    };
    let mut after = |change: &dyn Fn(&mut Desk)| {
        change(&mut desk);
        mem::swap(&mut screen.ui, &mut desk.ui);
        let scrolled = screen.scrolled();
        if scrolled < 1.0 {
            scroll(&mut screen, Point::new(300.0, 300.0));
        }
        mem::swap(&mut screen.ui, &mut desk.ui);
        scrolled
    };
    assert!(after(&|_| {}) < 1.0);
    let resize = |desk: &mut Desk| {
        desk.edit(Edit::Set {
            block: desk.rule().id,
            setting: Setting::FontSize(FontSize::new(20).unwrap()),
        });
    };
    assert!(after(&resize) > 30.0, "the same rule");
    let next_tier = |desk: &mut Desk| {
        let rule = desk.rule();
        desk.edit(Edit::MoveBase {
            from: rule.id,
            to: rule.tiers.as_ref().unwrap()[2].block,
            base: rule.listed.clone().unwrap(),
            last: LastBase::Refuse,
        });
        assert_ne!(desk.rule().id, rule.id);
    };
    assert!(after(&next_tier) < 1.0, "the rule of another tier");
}
