//! One comparison of a filter with the league's prices

use std::{
    future::Future,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use sift_filter::{BaseTypes, Document};
use sift_game::{Game, LeagueId};
use sift_net::HttpTransport;
use sift_pricing::{DIVINE_ORB, NinjaFeed, PriceBook};
use tokio::task::{JoinHandle, spawn_blocking};

use crate::{
    audit::{
        Audit,
        plan::{categories, unit},
    },
    pricing::{Age, Fetched, PricingService, WallClock},
};

/// Seconds the pricing service gets to replace prices that are no longer
/// fresh
pub(super) const GRACE: u64 = 15;

/// Where the audit's prices come from
pub trait AuditPrices: Send + Sync + 'static {
    /// The prices of `league`, or `None` when they are not to be had
    fn prices(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> impl Future<Output = Option<Fetched<PriceBook>>> + Send;

    /// The user asks to try again
    fn retry(&self) {}
}

impl<T: HttpTransport + 'static, W: WallClock> AuditPrices for PricingService<T, W> {
    async fn prices(&self, game: Game, league: &LeagueId) -> Option<Fetched<PriceBook>> {
        self.price_book(game, league)
            .await
            .inspect_err(|error| tracing::debug!(%error, "no prices to audit with"))
            .ok()
    }

    fn retry(&self) {
        self.retry_rejected();
    }
}

/// A finished comparison and what it was made from
#[derive(Clone)]
pub(super) struct Known {
    pub(super) audit: Arc<Audit>,
    pub(super) document: Arc<Document>,
    book: Fetched<PriceBook>,
}

impl Known {
    /// The Unix second after which the pricing service has newer prices
    pub(super) const fn fresh_until(&self) -> u64 {
        self.book
            .fetched_at
            .saturating_add(NinjaFeed::FRESH.as_secs())
    }

    /// Whether the pricing service calls these prices stale by now
    pub(super) const fn is_expired(&self, now: u64) -> bool {
        now >= self.fresh_until()
    }

    /// Whether newer prices should have come by now
    pub(super) const fn is_old(&self, now: u64) -> bool {
        now > self.fresh_until().saturating_add(GRACE)
    }
}

/// What to compare with the prices
pub(super) struct Input {
    pub(super) document: Arc<Document>,
    pub(super) bases: Arc<BaseTypes>,
    /// The latest comparison, which may still hold
    pub(super) known: Option<Known>,
}

/// A comparison under way; dropping it stops the work, requests for prices
/// included
pub(super) struct Work {
    pub(super) game: Game,
    task: JoinHandle<Found>,
    /// Taken once the prices are there
    input: Arc<Mutex<Option<Input>>>,
    wanted: Arc<AtomicBool>,
}

impl Work {
    /// Compare on other threads
    pub(super) fn start<P: AuditPrices>(
        prices: Arc<P>,
        (game, league): (Game, LeagueId),
        input: Input,
    ) -> Self {
        let wanted = Arc::new(AtomicBool::new(true));
        let input = Arc::new(Mutex::new(Some(input)));
        let compared = compare(
            prices,
            (game, league),
            Arc::clone(&input),
            Arc::clone(&wanted),
        );
        Self {
            game,
            task: tokio::spawn(compared),
            input,
            wanted,
        }
    }

    /// Compare `input` instead, if the prices are still on their way; gives
    /// it back when it is too late for that
    ///
    /// Starting over would repeat the request for them.
    pub(super) fn replace(&self, input: Input) -> Result<(), Input> {
        match &mut *self.input.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(waiting) => {
                *waiting = input;
                Ok(())
            }
            None => Err(input),
        }
    }

    /// Wait for the result, which can be taken once
    pub(super) async fn finish(&mut self) -> Found {
        (&mut self.task).await.unwrap_or_else(|error| {
            tracing::error!(%error, "the economy audit stopped");
            Found::NoPrices
        })
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.task.abort();
        // The comparing thread cannot be aborted, so it looks at this
        self.wanted.store(false, Ordering::Relaxed);
    }
}

/// What a comparison leads to
pub(super) enum Found {
    NoPrices,
    /// The prices are from this Unix second
    Stale(u64),
    /// Neither the filter nor the prices changed
    Same,
    New(Known),
}

/// Fetch the prices and compare the filter with them, unless that is what
/// the known comparison did
async fn compare<P: AuditPrices>(
    prices: Arc<P>,
    (game, league): (Game, LeagueId),
    input: Arc<Mutex<Option<Input>>>,
    wanted: Arc<AtomicBool>,
) -> Found {
    let Some(book) = prices.prices(game, &league).await else {
        return Found::NoPrices;
    };
    if book.age == Age::Stale {
        return Found::Stale(book.fetched_at);
    }
    let input = input.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(Input {
        document,
        bases,
        known,
    }) = input
    else {
        return Found::NoPrices;
    };
    let task = spawn_blocking(move || {
        let same = known.is_some_and(|known| {
            Arc::ptr_eq(&known.document, &document)
                && known.book.fetched_at == book.fetched_at
                && known.book.value == book.value
        });
        if same {
            return Some(Found::Same);
        }
        let wanted = || wanted.load(Ordering::Relaxed);
        let categories = categories(&document, &bases, &book.value, wanted)?;
        let audit = Audit {
            categories,
            divine: book.value.rates().rate(DIVINE_ORB, unit(game)),
            fetched_at: book.fetched_at,
            credit: book.source.credit(),
        };
        Some(Found::New(Known {
            audit: Arc::new(audit),
            document,
            book,
        }))
    });
    // `None` only when nobody waits for it
    task.await.ok().flatten().unwrap_or(Found::NoPrices)
}
