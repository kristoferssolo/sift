//! Checks as the database stores them

use sift_game::{Game, LeagueId};
use sift_store::{CheckRecord, CheckSummary, PriceRecord};

use crate::{
    history::{CheckedItem, EntryId, PastCheck},
    price_check::{CheckId, Reopen, Reopened, ShownPrice},
};

/// How a game is stored, which [`Game`]'s `FromStr` reads
pub(super) const fn game_key(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    }
}

pub(super) fn record(item: &CheckedItem, price: Option<(&ShownPrice, u64)>) -> CheckRecord {
    let at = price.map_or(item.at, |(_, at)| at);
    CheckRecord {
        game: game_key(item.game).to_owned(),
        league: item.league.0.clone(),
        at: seconds(at),
        name: item.name.clone(),
        base: item.base.clone(),
        price: price.map(|(price, _)| price_record(price)),
        item: item.text.as_str().to_owned(),
    }
}

/// A Unix time as SQLite stores it
pub(super) fn seconds(at: u64) -> i64 {
    i64::try_from(at).unwrap_or(i64::MAX)
}

pub(super) fn price_record(price: &ShownPrice) -> PriceRecord {
    PriceRecord {
        amount: price.amount,
        currency: price.currency.clone(),
        estimated: price.estimated,
    }
}

fn shown(price: PriceRecord) -> ShownPrice {
    ShownPrice {
        amount: price.amount,
        currency: price.currency,
        estimated: price.estimated,
    }
}

/// `None` for a time before 1970
pub(super) fn past_check(summary: CheckSummary, unreadable: bool) -> Option<PastCheck> {
    Some(PastCheck {
        id: EntryId(summary.id),
        name: summary.name,
        base: summary.base,
        price: summary.price.map(shown),
        at: u64::try_from(summary.at).ok()?,
        utc_offset: summary.utc_offset,
        unreadable,
    })
}

/// `None` for a game or time this version does not know
pub(super) fn reopen(entry: EntryId, record: CheckRecord, over: Option<CheckId>) -> Option<Reopen> {
    Some(Reopen {
        entry,
        game: record.game.parse().ok()?,
        league: LeagueId(record.league),
        text: record.item.as_str().into(),
        earlier: Reopened {
            price: record.price.map(shown),
            at: u64::try_from(record.at).ok()?,
        },
        over,
    })
}
