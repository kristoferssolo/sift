//! The pricing service against a temporary `cache.db` and recorded
//! responses replayed through the fixture transport
#![cfg(test)]

mod cache;
mod refresh;
mod settings;
mod sources;

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use sift_core::pricing::{Limiters, PricingService, WallClock};
use sift_game::Game;
use sift_net::{
    Cassette, FixtureTransport, HttpRequest, HttpResponse, HttpTransport, Interaction, Method,
    RecordedRequest, RecordedResponse, TransportError,
};
use sift_pricing::ItemNames;
use sift_store::Cache;
use sift_trade::LimiterConfig;
use tempfile::TempDir;
use tokio::{
    runtime::{Builder, Runtime},
    sync::watch,
};

/// 2026-12-21 16:20 UTC: the newest complete Currency Exchange hour is 15:00
const NOW: u64 = 1_797_870_000;
const NINJA_POE1: &str =
    "https://poe.ninja/poe1/api/economy/current/dense/overviews?league=Covens&language=en";
/// The `Cache-Control` poe.ninja sent with the recorded overviews
const NINJA_CACHE_CONTROL: &str =
    "public, max-age=600, stale-while-revalidate=300, stale-if-error=86400";
const LEAGUES_POE1: &str = "https://www.pathofexile.com/api/trade/data/leagues";
const LEAGUES_POE2: &str = "https://www.pathofexile.com/api/trade2/data/leagues";
const EXCHANGE_POE1_15: &str = "https://web.poecdn.com/api/currency-exchange/1797865200";
const EXCHANGE_POE1_16: &str = "https://web.poecdn.com/api/currency-exchange/1797868800";
/// How long a test waits for the service before failing
const PATIENCE: Duration = Duration::from_secs(10);

fn runtime() -> Runtime {
    Builder::new_current_thread().enable_all().build().unwrap()
}

/// A fixture from `sift-pricing`, which owns the parsers and their fixtures
fn fixture(name: &str) -> String {
    let path = format!(
        "{}/../sift-pricing/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn ok(url: &str, fixture_name: &str) -> Interaction {
    respond(url, 200, &fixture(fixture_name))
}

fn respond(url: &str, status: u16, body: &str) -> Interaction {
    Interaction {
        request: RecordedRequest {
            method: Method::Get,
            url: url.to_owned(),
        },
        response: RecordedResponse {
            status,
            headers: vec![("Cache-Control".to_owned(), NINJA_CACHE_CONTROL.to_owned())],
            body: body.to_owned(),
        },
    }
}

/// A clock the test moves by hand, which records every sleep the refresher
/// starts
#[derive(Clone, Debug)]
struct TestClock {
    now: watch::Sender<u64>,
    sleeps: watch::Sender<Vec<u64>>,
}

impl TestClock {
    fn new(now: u64) -> Self {
        Self {
            now: watch::Sender::new(now),
            sleeps: watch::Sender::new(Vec::new()),
        }
    }

    fn now(&self) -> u64 {
        *self.now.borrow()
    }

    fn advance(&self, seconds: u64) {
        self.now
            .send_modify(|now| *now = now.saturating_add(seconds));
    }

    fn advance_to(&self, unix: u64) {
        self.now.send_modify(|now| *now = unix.max(*now));
    }

    /// Every wake-up time the refresher asked for so far
    fn sleeps(&self) -> Vec<u64> {
        self.sleeps.borrow().clone()
    }

    /// Wait until the refresher has gone to sleep `count` times; the time
    /// it last asked to wake up at
    async fn sleeping(&self, count: usize) -> u64 {
        let mut sleeps = self.sleeps.subscribe();
        let sleeps =
            tokio::time::timeout(PATIENCE, sleeps.wait_for(|sleeps| sleeps.len() >= count))
                .await
                .expect("the refresher went to sleep in time")
                .unwrap();
        sleeps[count.saturating_sub(1)]
    }
}

impl WallClock for TestClock {
    fn unix_now(&self) -> u64 {
        self.now()
    }

    fn sleep_until(&self, unix: u64) -> impl Future<Output = ()> + Send {
        self.sleeps.send_modify(|sleeps| sleeps.push(unix));
        let mut now = self.now.subscribe();
        async move {
            let _ = now.wait_for(|now| *now >= unix).await;
        }
    }
}

/// The fixture transport, shared so the test can inspect it
#[derive(Clone, Debug)]
struct Replay(Arc<FixtureTransport>);

impl Replay {
    fn new(interactions: Vec<Interaction>) -> Self {
        Self(Arc::new(FixtureTransport::new(Cassette { interactions })))
    }

    fn urls(&self) -> Vec<String> {
        self.0
            .received()
            .into_iter()
            .map(|request| request.url)
            .collect()
    }
}

impl HttpTransport for Replay {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        self.0.send(request)
    }
}

/// A transport whose first request never answers, then replays
#[derive(Clone, Debug)]
struct Hang {
    replay: Replay,
    hung: Arc<AtomicBool>,
    /// Set once the hung request is dropped
    abandoned: Arc<AtomicBool>,
}

impl Hang {
    fn new(replay: Replay) -> Self {
        Self {
            replay,
            hung: Arc::default(),
            abandoned: Arc::default(),
        }
    }

    fn is_hung(&self) -> bool {
        self.hung.load(Ordering::SeqCst)
    }

    fn was_abandoned(&self) -> bool {
        self.abandoned.load(Ordering::SeqCst)
    }
}

/// Sets its flag when dropped
struct OnDrop(Arc<AtomicBool>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl HttpTransport for Hang {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        if self.hung.swap(true, Ordering::SeqCst) {
            self.replay.send(request).await
        } else {
            let _abandoned = OnDrop(Arc::clone(&self.abandoned));
            std::future::pending().await
        }
    }
}

/// Wait, yielding to the service's tasks, until `done` holds
async fn until(mut done: impl FnMut() -> bool) {
    tokio::time::timeout(PATIENCE, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("the condition held in time");
}

/// A service over a temporary cache directory
struct Harness {
    dir: TempDir,
    clock: TestClock,
}

impl Harness {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            clock: TestClock::new(NOW),
        }
    }

    async fn service<T: HttpTransport + Clone + 'static>(
        &self,
        transport: &T,
    ) -> PricingService<T, TestClock> {
        let cache = Cache::open(self.dir.path()).await.unwrap();
        // Hosts that name no policy pause after each response; keep tests fast
        let limiters = Limiters::with_config(LimiterConfig {
            margin: Duration::ZERO,
            discovery_backoff: Duration::from_millis(1),
        });
        PricingService::new(transport.clone(), cache, self.clock.clone(), limiters)
    }
}

fn names(game: Game) -> ItemNames {
    ItemNames::from_tables(&sift_data::baseline(game).unwrap())
}
