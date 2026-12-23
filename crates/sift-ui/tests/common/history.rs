//! Past price checks for the window tests

use sift_core::{
    history::{Checks, EntryId, HistoryState, PastCheck},
    price_check::ShownPrice,
};
use sift_game::Game;
use sift_ui::{
    Effect, Message, Ui,
    tabs::{
        Message as TabMessage, Tab,
        history::{Event, Message as HistoryMessage},
    },
};

use crate::common::NOW;

/// A check of the ring `name` this many minutes before [`NOW`]
#[must_use]
pub fn past(id: i64, name: &str, minutes: u64) -> PastCheck {
    PastCheck {
        id: EntryId(id),
        name: name.to_owned(),
        base: Some("Prismatic Ring".to_owned()),
        price: Some(ShownPrice {
            amount: 38.0,
            currency: "Chaos Orb".to_owned(),
            estimated: true,
        }),
        at: NOW.saturating_sub(minutes.saturating_mul(60)),
        utc_offset: 0,
        unreadable: false,
    }
}

/// `count` checks, half an hour apart; the newest has the id `count`
#[must_use]
pub fn many(count: u64) -> Vec<PastCheck> {
    let ids = (1..=count).rev().zip((0..).step_by(30));
    ids.map(|(id, minutes)| past(id.cast_signed(), &format!("Ring {id}"), minutes))
        .collect()
}

#[must_use]
pub fn ready(game: Game, checks: Vec<PastCheck>) -> HistoryState {
    let mut state = HistoryState::default();
    state.set_checks(game, Checks::Ready(checks.into()));
    state
}

/// The window on the history tab of `game` with these checks
#[must_use]
pub fn window(game: Game, state: &HistoryState) -> Ui {
    let mut ui = Ui::new(game, NOW);
    ui.history(state, NOW);
    let check = crate::common::check(1, game, crate::common::listed());
    ui.price_check(&crate::common::active(check), NOW);
    ui.update(Message::Open(Tab::History), NOW);
    ui
}

#[must_use]
pub const fn message(game: Game, event: Event) -> Message {
    Message::Tab(TabMessage::History(HistoryMessage { game, event }))
}

pub fn send(ui: &mut Ui, game: Game, event: Event) -> Option<Effect> {
    ui.update(message(game, event), NOW).effect
}
