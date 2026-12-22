//! The price card on macOS without the game
//!
//! Feeds a fixture item through the real parse, stat match, query and loot
//! filter verdict, then prices it through the trade client over the fixture
//! transport, and shows the card in the regular-window host. Replies arrive
//! after a delay, so the loading state shows first.
//!
//! ```text
//! cargo run -p sift-app --example price_check -- poe2
//! cargo run -p sift-app --example price_check -- poe1 --delay-ms 2000
//! cargo run -p sift-app --example price_check -- no-matches
//! cargo run -p sift-app --example price_check -- throttled
//! ```
//!
//! The hotkey and clipboard path arrives with I2. Close the window or press
//! Ctrl+C to quit.

use std::time::Duration;

use clap::{Parser, ValueEnum};
use color_eyre::eyre::Result;
use sift_core::{
    price_check::{GameData, PriceChecker},
    pricing::WallClock,
};
use sift_filter::Document;
use sift_game::{Game, LeagueId};
use sift_net::{
    FixtureTransport, HttpRequest, HttpResponse, HttpTransport, TokioClock, TradeClient,
    TransportError,
};
use sift_shell::Shell;
use sift_shell_winit::RegularWindow;
use sift_trade::{RateLimiter, TradeApi};
use tokio::{runtime::Builder, sync::watch};

const POE1_RING: &str = include_str!("../../sift-item/tests/fixtures/poe1/rare-ring-basic.txt");
const POE2_RING: &str =
    include_str!("../../sift-item/tests/fixtures/poe2/ee2-rare-with-implicit.txt");
const POE1_LISTED: &str = include_str!("../../sift-core/tests/fixtures/price_check/poe1-ring.json");
const POE1_NO_MATCHES: &str =
    include_str!("../../sift-core/tests/fixtures/price_check/poe1-no-matches.json");
const POE2_LISTED: &str = include_str!("../../sift-core/tests/fixtures/price_check/poe2-ring.json");
const POE2_THROTTLED: &str =
    include_str!("../../sift-core/tests/fixtures/price_check/poe2-throttled.json");

/// A loot filter that shows rare rings
const SHOW_RINGS: &str = "Show\n  Class \"Rings\"\n  Rarity Rare\n";
/// A loot filter that hides rare rings
const HIDE_RINGS: &str = "Hide\n  Class \"Rings\"\n  Rarity Rare\n";

/// 2026-12-21 16:20 UTC, minutes after the cassettes' listings
const NOW: u64 = 1_797_870_000;

/// Price check demo in a regular window
#[derive(Debug, Parser)]
struct Args {
    /// What to price
    #[arg(value_enum, default_value_t = Scenario::Poe2)]
    scenario: Scenario,

    /// Delay before each trade reply, in milliseconds
    #[arg(long, default_value_t = 800)]
    delay_ms: u64,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Scenario {
    /// A Path of Exile 1 rare ring with four listings
    Poe1,
    /// A Path of Exile 2 rare ring with four listings
    Poe2,
    /// A Path of Exile 1 ring the loot filter hides and no listing matches
    NoMatches,
    /// A Path of Exile 2 ring whose fetch hits the rate limit
    Throttled,
}

impl Scenario {
    const fn game(self) -> Game {
        match self {
            Self::Poe1 | Self::NoMatches => Game::Poe1,
            Self::Poe2 | Self::Throttled => Game::Poe2,
        }
    }

    const fn item(self) -> &'static str {
        match self.game() {
            Game::Poe1 => POE1_RING,
            Game::Poe2 => POE2_RING,
        }
    }

    const fn cassette(self) -> &'static str {
        match self {
            Self::Poe1 => POE1_LISTED,
            Self::Poe2 => POE2_LISTED,
            Self::NoMatches => POE1_NO_MATCHES,
            Self::Throttled => POE2_THROTTLED,
        }
    }

    const fn filter(self) -> &'static str {
        match self {
            Self::NoMatches => HIDE_RINGS,
            Self::Poe1 | Self::Poe2 | Self::Throttled => SHOW_RINGS,
        }
    }
}

/// The cassettes' wall clock, so listing ages stay the same
struct DemoClock;

impl WallClock for DemoClock {
    fn unix_now(&self) -> u64 {
        NOW
    }
}

/// A fixture transport that answers after a delay, as a slow network would
struct Delayed {
    inner: FixtureTransport,
    delay: Duration,
}

impl HttpTransport for Delayed {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        tokio::time::sleep(self.delay).await;
        self.inner.send(request).await
    }
}

fn main() -> Result<()> {
    color_eyre::install()?;
    let args = Args::parse();
    let scenario = args.scenario;
    let game = scenario.game();

    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let (core, channels) = sift_core::channels(game);
    let transport = Delayed {
        inner: FixtureTransport::from_json(scenario.cassette())?,
        delay: Duration::from_millis(args.delay_ms),
    };
    let client = TradeClient::new(transport, TradeApi::new(game), RateLimiter::new(TokioClock));
    let data = GameData::baseline(game)?.with_filter(Document::parse(scenario.filter(), game));
    let checker =
        PriceChecker::new(channels.price_check.clone(), DemoClock).with_game(data, client);
    let core_task = runtime.spawn(sift_core::run(channels));

    let check = runtime.spawn(async move {
        let league = LeagueId("Standard".to_owned());
        if let Err(error) = checker.check(game, scenario.item(), league).await {
            eprintln!("price check failed: {error}");
        }
    });

    let (shutdown_tx, shutdown) = watch::channel(false);
    runtime.spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = shutdown_tx.send(true);
    });

    let window = RegularWindow::new(core, runtime.handle().clone(), shutdown);
    window.run()?;

    check.abort();
    core_task.abort();
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}
