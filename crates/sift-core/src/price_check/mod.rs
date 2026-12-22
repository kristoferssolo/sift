//! Price checks: from clipboard text to an item card, then its listings
//!
//! [`PriceChecker::check`] runs the core loop after the copy. It parses the
//! item, matches its stats, builds the trade query and asks the loot filter
//! for a verdict, then publishes the card at once, so the UI renders it
//! before any request. One trade search and one fetch follow, and their
//! listings or failure replace the loading state. A newer check replaces
//! the card and cancels the older check's requests.
//!
//! The state goes out on a `watch` channel: views always see the newest
//! check and never a queue of stale ones. Every check takes an explicit
//! [`Game`].

mod failure;
mod prepare;

use std::sync::{Arc, Mutex, PoisonError};

use sift_game::{Clock as _, Game, LeagueId};
use sift_net::{HttpTransport, TokioClock, TradeClient};
use sift_trade::Listing;
use thiserror::Error;
use tokio::sync::watch;

pub use crate::price_check::{
    failure::Failure,
    prepare::{GameData, ItemCard, PrepareError},
};
use crate::pricing::{SystemWallClock, WallClock};

/// Identifies one price check, so a view can tell a new card from new prices
/// for the card it shows
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CheckId(pub u64);

/// The newest price check, as views see it
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PriceCheckState {
    /// No check has run yet
    #[default]
    Idle,
    Active(Arc<PriceCheck>),
}

/// One price check: the card and what is known about its prices
#[derive(Clone, Debug, PartialEq)]
pub struct PriceCheck {
    pub id: CheckId,
    pub league: LeagueId,
    pub card: ItemCard,
    pub prices: Prices,
}

/// The prices of a check
#[derive(Clone, Debug, PartialEq)]
pub enum Prices {
    /// The search or fetch is in flight
    Loading,
    Listed(Results),
    Failed(Failure),
}

/// A search's match count and the cheapest listings it fetched
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    /// Listings that matched
    pub total: u64,
    /// The total is an estimate
    pub inexact: bool,
    /// Fetched listings in price order; sold and unreadable ones are left
    /// out
    pub listings: Vec<Listing>,
    /// When the listings were fetched, in Unix seconds, so views can show
    /// each listing's age without a clock of their own
    pub checked_at: u64,
}

/// Why a check produced no card
#[derive(Debug, Error)]
pub enum CheckError {
    #[error("no price check data for {0}")]
    Unsupported(Game),
    #[error(transparent)]
    Prepare(#[from] PrepareError),
}

/// One game's data and trade client
struct Engine<T> {
    data: GameData,
    client: TradeClient<T>,
}

/// Runs price checks and publishes their state
pub struct PriceChecker<T, W = SystemWallClock> {
    engines: Vec<Engine<T>>,
    state: watch::Sender<PriceCheckState>,
    clock: W,
    /// Held while a check publishes its card and cancels older requests, so
    /// a check that lost the race never cancels the newest one
    starting: Mutex<()>,
}

impl<T: HttpTransport, W: WallClock> PriceChecker<T, W> {
    /// A checker without games that publishes to `state`
    #[must_use]
    pub const fn new(state: watch::Sender<PriceCheckState>, clock: W) -> Self {
        Self {
            engines: Vec::new(),
            state,
            clock,
            starting: Mutex::new(()),
        }
    }

    /// Check items of `data`'s game with `client`, replacing that game's
    /// earlier data and client
    #[must_use]
    pub fn with_game(mut self, data: GameData, client: TradeClient<T>) -> Self {
        let game = data.game();
        self.engines.retain(|engine| engine.data.game() != game);
        self.engines.push(Engine { data, client });
        self
    }

    /// Price `text` as an item of `game` in `league`
    ///
    /// Publishes the card with [`Prices::Loading`] before the first request,
    /// then the listings or the failure, unless a newer check replaced this
    /// one. Returns once the prices are published.
    ///
    /// # Errors
    ///
    /// Returns [`CheckError`], publishing nothing, when `game` has no data
    /// or the text is not one of its items.
    pub async fn check(
        &self,
        game: Game,
        text: &str,
        league: LeagueId,
    ) -> Result<CheckId, CheckError> {
        let engine = self
            .engines
            .iter()
            .find(|engine| engine.data.game() == game)
            .ok_or(CheckError::Unsupported(game))?;
        let card = engine.data.prepare(text)?;
        let query = card.query.clone();
        let (id, request) = {
            let _starting = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
            let id = self.publish(card, league.clone());
            for other in &self.engines {
                if other.data.game() != game {
                    other.client.cancel();
                }
            }
            // The call itself cancels this client's older check
            (id, engine.client.price_check(&league, &query))
        };
        let prices = match request.await {
            Ok(check) => Prices::Listed(Results {
                total: check.search.total,
                inexact: check.search.inexact,
                listings: check.listings.listings,
                checked_at: self.clock.unix_now(),
            }),
            Err(error) => Prices::Failed(Failure::of(&error, TokioClock.now())),
        };
        self.settle(id, prices);
        Ok(id)
    }

    /// Publish `card` as the newest check, with the id after the replaced
    /// check's
    fn publish(&self, card: ItemCard, league: LeagueId) -> CheckId {
        let mut id = CheckId(0);
        self.state.send_modify(|state| {
            if let PriceCheckState::Active(replaced) = state {
                id = CheckId(replaced.id.0.wrapping_add(1));
            }
            *state = PriceCheckState::Active(Arc::new(PriceCheck {
                id,
                league,
                card,
                prices: Prices::Loading,
            }));
        });
        id
    }

    /// Publish `prices` if check `id` is still the newest
    fn settle(&self, id: CheckId, prices: Prices) {
        self.state.send_if_modified(|state| match state {
            PriceCheckState::Active(check) if check.id == id => {
                Arc::make_mut(check).prices = prices;
                true
            }
            PriceCheckState::Active(_) | PriceCheckState::Idle => false,
        });
    }
}
