//! The tabbed window on macOS without the game
//!
//! Feeds a fixture item through the real parse, stat match, query and loot
//! filter verdict, then prices it through the trade client over the fixture
//! transport, and shows the window in the regular-window host. Replies
//! arrive after a delay, so the loading state shows first. Search, more
//! listings and the rate limit work as with the live site; a whisper is
//! printed instead of sent, once per click. The listings are fixtures, so a
//! changed search finds the same ones.
//!
//! Click a mod to use it or leave it out, and a bound to type a new one. The
//! wheel and the arrow keys step a bound, Tab moves on, Space switches the
//! mod, Enter searches and Escape undoes the edit. Edits mark the listings
//! as out of date and send nothing.
//!
//! The filter editor works on a copy of a fixture filter in a temporary
//! folder, whose path is printed, so that you can change the file behind
//! the editor's back. The folder goes when the demo quits.
//!
//! The Regex tab has the bundled mods of both games. Its presets go to a
//! temporary folder that is deleted when the demo ends.
//!
//! ```text
//! cargo run -p sift-app --example price_check -- poe1
//! cargo run -p sift-app --example price_check -- poe2 --delay-ms 2000
//! cargo run -p sift-app --example price_check -- unique
//! cargo run -p sift-app --example price_check -- no-matches
//! cargo run -p sift-app --example price_check -- throttled
//! ```
//!
//! The hotkey and clipboard path arrives with I2. Close the desktop window
//! or press Ctrl+C to quit; the window inside it closes for good, as only
//! the hotkey opens it again.

use std::{
    fs,
    future::{Future, ready},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use clap::{Parser, ValueEnum};
use color_eyre::eyre::Result;
use sift_core::{
    GameAction, UnixClock,
    filter_editor::{self, FilterEditor},
    price_check::{GameData, PriceBooks, PriceChecker},
    pricing::{Age, Fetched, WallClock},
    regex::{self, RegexService},
};
use sift_game::{Game, LeagueId};
use sift_net::{
    FixtureTransport, HttpRequest, HttpResponse, HttpTransport, Method, TokioClock, TradeClient,
    TransportError,
};
use sift_pricing::{PriceBook, PriceLine, Rates, Source};
use sift_shell::Shell;
use sift_shell_winit::RegularWindow;
use sift_store::State;
use sift_trade::{RateLimiter, TradeApi};
use tokio::{
    runtime::Builder,
    sync::{mpsc, watch},
};

/// Embeds a fixture of another crate
macro_rules! fixture {
    ($crate_name:literal, $path:literal) => {
        include_str!(concat!("../../", $crate_name, "/tests/fixtures/", $path))
    };
}

const POE1_RING: &str = fixture!("sift-item", "poe1/rare-ring-basic.txt");
const POE1_ARMOUR: &str = fixture!("sift-item", "poe1/rare-body-armour-advanced.txt");
const POE1_UNIQUE: &str = fixture!("sift-item", "poe1/unique-two-hand-sword-basic.txt");
const POE2_RING: &str = fixture!("sift-item", "poe2/ee2-rare-with-implicit.txt");
const POE2_ARMOUR: &str = fixture!("sift-item", "poe2/ee2-armour-high-value-rare-item.txt");

const POE1_ARMOUR_LISTED: &str = fixture!("sift-core", "price_check/poe1-armour.json");
const POE1_UNIQUE_LISTED: &str = fixture!("sift-core", "price_check/poe1-unique.json");
const POE1_NO_MATCHES: &str = fixture!("sift-core", "price_check/poe1-no-matches.json");
const POE2_ARMOUR_LISTED: &str = fixture!("sift-core", "price_check/poe2-armour.json");
const POE2_THROTTLED: &str = fixture!("sift-core", "price_check/poe2-throttled.json");

/// Loot filters with tiers of rare armour that hide rare rings
const POE1_FILTER: &str = fixture!("sift-core", "filter_editor/poe1.filter");
const POE2_FILTER: &str = fixture!("sift-core", "filter_editor/poe2.filter");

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
    /// A Path of Exile 1 rare body armour with two pages of listings
    Poe1,
    /// A Path of Exile 2 rare body armour with two pages of listings
    Poe2,
    /// A Path of Exile 1 unique with an estimated price
    Unique,
    /// A Path of Exile 1 ring the loot filter hides and no listing matches
    NoMatches,
    /// A Path of Exile 2 ring whose fetch hits the rate limit
    Throttled,
}

impl Scenario {
    const fn game(self) -> Game {
        match self {
            Self::Poe1 | Self::Unique | Self::NoMatches => Game::Poe1,
            Self::Poe2 | Self::Throttled => Game::Poe2,
        }
    }

    const fn item(self) -> &'static str {
        match self {
            Self::Poe1 => POE1_ARMOUR,
            Self::Poe2 => POE2_ARMOUR,
            Self::Unique => POE1_UNIQUE,
            Self::NoMatches => POE1_RING,
            Self::Throttled => POE2_RING,
        }
    }

    /// The name and text of the game's loot filter
    const fn filter(self) -> (&'static str, &'static str) {
        match self.game() {
            Game::Poe1 => ("Mapping.filter", POE1_FILTER),
            Game::Poe2 => ("Atlas.filter", POE2_FILTER),
        }
    }

    const fn cassette(self) -> &'static str {
        match self {
            Self::Poe1 => POE1_ARMOUR_LISTED,
            Self::Poe2 => POE2_ARMOUR_LISTED,
            Self::Unique => POE1_UNIQUE_LISTED,
            Self::NoMatches => POE1_NO_MATCHES,
            Self::Throttled => POE2_THROTTLED,
        }
    }
}

/// A clock that starts minutes after the cassettes' listings
#[derive(Clone, Copy)]
struct DemoClock {
    started: Instant,
}

impl WallClock for DemoClock {
    fn unix_now(&self) -> u64 {
        NOW.saturating_add(self.started.elapsed().as_secs())
    }
}

/// Replays a cassette after a delay, as a slow network would, and from its
/// start for every search
struct Demo {
    cassette: &'static str,
    playing: Mutex<Option<Arc<FixtureTransport>>>,
    delay: Duration,
}

impl Demo {
    fn playing(&self, restart: bool) -> Result<Arc<FixtureTransport>, TransportError> {
        let mut playing = self.playing.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(transport) = playing.as_ref().filter(|_| !restart) {
            return Ok(Arc::clone(transport));
        }
        let transport = Arc::new(FixtureTransport::from_json(self.cassette)?);
        *playing = Some(Arc::clone(&transport));
        drop(playing);
        Ok(transport)
    }
}

impl HttpTransport for Demo {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        tokio::time::sleep(self.delay).await;
        let transport = self.playing(request.method == Method::Post)?;
        transport.send(request).await
    }
}

/// Prices of one unique, as poe.ninja would give them
struct DemoBooks;

impl PriceBooks for DemoBooks {
    fn price_book(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> impl Future<Output = Option<Fetched<PriceBook>>> + Send {
        let mut book = PriceBook::new(game, league.clone(), Rates::new("Chaos Orb"));
        book.push(PriceLine {
            category: "UniqueWeapon".to_owned(),
            name: "Starforge".to_owned(),
            variant: Some("Infernal Sword, 6L".to_owned()),
            value: 705.0,
            change: None,
            volume: None,
        });
        ready(Some(Fetched {
            value: Arc::new(book),
            source: Source::PoeNinja,
            fetched_at: NOW,
            age: Age::Fresh,
        }))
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
    let clock = DemoClock {
        started: Instant::now(),
    };
    let (mut core, mut channels) = sift_core::channels(game);
    core.clock = UnixClock::new(clock);
    let (prices, requests) = mpsc::channel(4);
    let (actions, mut clicks) = mpsc::channel(4);
    channels.services.prices = Some(prices);
    channels.services.game = Some(actions);
    let (filter, filter_requests) = filter_editor::requests();
    channels.services.filter = Some(filter);

    let transport = Demo {
        cassette: scenario.cassette(),
        playing: Mutex::default(),
        delay: Duration::from_millis(args.delay_ms),
    };
    let client = TradeClient::new(transport, TradeApi::new(game), RateLimiter::new(TokioClock));
    let data = GameData::baseline(game)?;
    let folder = tempfile::tempdir()?;
    let (name, text) = scenario.filter();
    let path = folder.path().join(name);
    fs::write(&path, text)?;
    eprintln!("filter: {}", path.display());
    let editor = FilterEditor::new(channels.filter.clone(), channels.price_check.clone())
        .with_filter(data.filter(), path, folder.path().join("data"));
    let checker = PriceChecker::new(channels.price_check.clone(), clock)
        .with_books(DemoBooks)
        .with_game(data, client);
    let presets = tempfile::tempdir()?;
    let store = runtime.block_on(State::open(presets.path()))?;
    let (searches, inbox) = regex::requests();
    channels.services.regex = Some(searches);
    let regexes = RegexService::new(channels.regex.clone(), store);
    let regex_task = runtime.spawn(regexes.serve(inbox));
    let core_task = runtime.spawn(sift_core::run(channels));

    let editor = runtime.spawn(editor.serve(filter_requests));
    let check = runtime.spawn(async move {
        let league = LeagueId("Standard".to_owned());
        let check = async {
            if let Err(error) = checker.check(game, scenario.item(), league).await {
                eprintln!("price check failed: {error}");
            }
        };
        tokio::join!(check, checker.serve(requests));
    });
    runtime.spawn(async move {
        while let Some(GameAction::Whisper(whisper)) = clicks.recv().await {
            eprintln!("whisper: {}", whisper.as_str());
        }
    });

    let (shutdown_tx, shutdown) = watch::channel(false);
    runtime.spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = shutdown_tx.send(true);
    });

    let window = RegularWindow::new(core, runtime.handle().clone(), shutdown);
    window.run()?;

    editor.abort();
    check.abort();
    regex_task.abort();
    core_task.abort();
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}
