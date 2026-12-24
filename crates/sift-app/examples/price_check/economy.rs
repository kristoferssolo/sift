//! Tiers and invented prices for the demo's economy audit

use std::{future::Future, sync::Arc, time::Duration};

use sift_core::{
    CoreChannels,
    audit::{AuditPrices, AuditService},
    filter_editor::{FilterEditor, Requests, SavedFilter},
    pricing::{Age, Fetched, WallClock},
};
use sift_game::{Game, LeagueId};
use sift_pricing::{ExchangeCategory, Feed, NinjaFeed, PriceBook, Source};
use tokio::sync::mpsc;

use crate::{DemoClock, NOW};

/// Loot filters whose tiers do not fit the invented prices below
const POE1_TIERS: &str = fixture!("sift-core", "audit/poe1.filter");
const POE2_TIERS: &str = fixture!("sift-core", "audit/poe2.filter");
const POE1_MARKET: &str = fixture!("sift-core", "audit/poe1-prices.json");
const POE2_MARKET: [(ExchangeCategory, &str); 3] = [
    (
        ExchangeCategory::Currency,
        fixture!("sift-core", "audit/poe2-currency.json"),
    ),
    (
        ExchangeCategory::Essences,
        fixture!("sift-core", "audit/poe2-essences.json"),
    ),
    (
        ExchangeCategory::Runes,
        fixture!("sift-core", "audit/poe2-runes.json"),
    ),
];

/// Rules in tiers that no longer fit the prices
#[must_use]
pub const fn tiers(game: Game) -> &'static str {
    match game {
        Game::Poe1 => POE1_TIERS,
        Game::Poe2 => POE2_TIERS,
    }
}

/// Invented prices for the economy audit, which count as fetched again each
/// time they would no longer be fresh
struct Market {
    clock: DemoClock,
    delay: Duration,
}

impl AuditPrices for Market {
    async fn prices(&self, game: Game, league: &LeagueId) -> Option<Fetched<PriceBook>> {
        tokio::time::sleep(self.delay).await;
        let league = league.clone();
        let books = match game {
            Game::Poe1 => vec![(NinjaFeed::Poe1 { league }, POE1_MARKET)],
            Game::Poe2 => POE2_MARKET
                .into_iter()
                .map(|(category, body)| {
                    let league = league.clone();
                    (NinjaFeed::Poe2 { league, category }, body)
                })
                .collect(),
        };
        let mut books = books
            .into_iter()
            .filter_map(|(feed, body)| feed.parse(body.as_bytes()).ok());
        let mut book = books.next()?;
        for other in books {
            book.merge(other);
        }
        let now = self.clock.unix_now();
        let age = now
            .saturating_sub(NOW)
            .checked_rem(NinjaFeed::FRESH.as_secs());
        Some(Fetched {
            value: Arc::new(book),
            source: Source::PoeNinja,
            fetched_at: now.saturating_sub(age.unwrap_or(0)),
            age: Age::Fresh,
        })
    }
}

/// The audit of the `filters` in `editor`, which gets the moves through `edits`,
/// with prices that take `delay` to arrive
pub fn audit(
    (clock, delay): (DemoClock, Duration),
    filters: &[SavedFilter],
    editor: &FilterEditor,
    edits: Requests,
    channels: &mut CoreChannels,
) -> impl Future<Output = ()> + Send + use<> {
    let (requests, received) = mpsc::channel(4);
    channels.services.audit = Some(requests);
    let service = AuditService::new(
        Market { clock, delay },
        clock,
        editor.open_filters(),
        edits,
        channels.audit.clone(),
    );
    filters
        .iter()
        .fold(service, AuditService::with_filter)
        .with_preferences(channels.preferences.subscribe())
        .serve(received, channels.audit_shown.clone())
}
