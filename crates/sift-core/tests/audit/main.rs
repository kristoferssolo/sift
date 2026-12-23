//! The economy audit on hand-written filters and invented prices
#![cfg(test)]

mod apply;
mod plan;
mod service;
mod settings;

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use sift_core::{
    CoreHandle,
    audit::{Audit, AuditPrices, AuditService, Category, Change, GameAudit, Request, Status},
    channels,
    filter_editor::{self, FilterAction, FilterEditor, FilterRequest, FilterView, SavedFilter},
    pricing::{Age, Fetched, WallClock},
    settings::{GamePreferences, Preferences},
};
use sift_filter::BaseTypes;
use sift_game::{Game, LeagueId};
use sift_pricing::{ExchangeCategory, Feed, NinjaFeed, PriceBook, PriceLine, Source};
use tempfile::TempDir;
use tokio::{
    sync::{mpsc, watch},
    time::{Instant, timeout},
};

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];
/// When every test starts
const START: u64 = 1_766_300_000;

fn read(name: &str) -> String {
    let path = format!("{}/tests/fixtures/audit/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn filter(game: Game) -> String {
    match game {
        Game::Poe1 => read("poe1.filter"),
        Game::Poe2 => read("poe2.filter"),
    }
}

fn book(game: Game) -> PriceBook {
    let league = LeagueId("Standard".into());
    let parse = |feed: NinjaFeed, name: &str| feed.parse(read(name).as_bytes()).unwrap();
    match game {
        Game::Poe1 => parse(NinjaFeed::Poe1 { league }, "poe1-prices.json"),
        Game::Poe2 => ExchangeCategory::ALL
            .into_iter()
            .map(|category| {
                let league = league.clone();
                let name = format!("poe2-{}.json", category.as_str().to_lowercase());
                parse(NinjaFeed::Poe2 { league, category }, &name)
            })
            .reduce(|mut all, book| {
                assert!(all.merge(book));
                all
            })
            .unwrap(),
    }
}

/// `book` with every line changed by `change`
fn adjusted(book: &PriceBook, change: impl Fn(&mut PriceLine)) -> PriceBook {
    let mut adjusted = PriceBook::new(book.game(), book.league().clone(), book.rates().clone());
    for line in book.lines() {
        let mut line = line.clone();
        change(&mut line);
        adjusted.push(line);
    }
    adjusted
}

/// Tokio's paused time as a wall clock
#[derive(Clone, Copy)]
struct TestClock(Instant);

impl WallClock for TestClock {
    fn unix_now(&self) -> u64 {
        START.saturating_add(self.0.elapsed().as_secs())
    }
}

/// What happens in the middle of the audit's work
type Interruption = Box<dyn FnOnce() + Send>;

/// The clock of the audit alone, which runs [`Self::interruption`] when it
/// is read next
struct AuditClock {
    clock: TestClock,
    interruption: Arc<Mutex<Option<Interruption>>>,
}

impl WallClock for AuditClock {
    fn unix_now(&self) -> u64 {
        let interruption = self.interruption.lock().unwrap().take();
        if let Some(interrupt) = interruption {
            interrupt();
        }
        self.clock.unix_now()
    }
}

/// Prices a test sets, fetched again once they are no longer fresh unless
/// [`FakePrices::fetched_at`] says when
struct FakePrices {
    book: Mutex<Option<Arc<PriceBook>>>,
    fetched_at: Mutex<Option<u64>>,
    cached_at: Mutex<Option<u64>>,
    /// Calls wait while this is false
    open: watch::Sender<bool>,
    calls: AtomicUsize,
    /// The league of the newest call
    league: Mutex<Option<LeagueId>>,
    /// Calls that got past [`Self::open`]
    served: AtomicUsize,
    retries: AtomicUsize,
    clock: TestClock,
}

impl FakePrices {
    fn set(&self, book: Option<PriceBook>) {
        *self.book.lock().unwrap() = book.map(Arc::new);
        *self.cached_at.lock().unwrap() = None;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
}

/// The audit keeps one handle, the test the other
struct Prices(Arc<FakePrices>);

impl AuditPrices for Prices {
    async fn prices(&self, _: Game, league: &LeagueId) -> Option<Fetched<PriceBook>> {
        *self.0.league.lock().unwrap() = Some(league.clone());
        self.0.calls.fetch_add(1, Ordering::Relaxed);
        let mut open = self.0.open.subscribe();
        open.wait_for(|open| *open).await.ok()?;
        self.0.served.fetch_add(1, Ordering::Relaxed);
        let value = self.0.book.lock().unwrap().clone()?;
        let now = self.0.clock.unix_now();
        let is_fresh = |at: &u64| now < at.saturating_add(NinjaFeed::FRESH.as_secs());
        let cached = self.0.cached_at.lock().unwrap().filter(is_fresh);
        let cached = *self
            .0
            .cached_at
            .lock()
            .unwrap()
            .insert(cached.unwrap_or(now));
        let fetched_at = self.0.fetched_at.lock().unwrap().unwrap_or(cached);
        let fresh = is_fresh(&fetched_at);
        Some(Fetched {
            value,
            source: Source::PoeNinja,
            fetched_at,
            age: if fresh { Age::Fresh } else { Age::Stale },
        })
    }

    fn retry(&self) {
        self.0.retries.fetch_add(1, Ordering::Relaxed);
    }
}

/// The audit and the filter editor behind the core's channels
struct Bench {
    dir: TempDir,
    game: Game,
    core: CoreHandle,
    preferences: watch::Sender<Preferences>,
    prices: Arc<FakePrices>,
    interruption: Arc<Mutex<Option<Interruption>>>,
    answered: u64,
}

impl Bench {
    /// `text` in the filter file of `game`, whose audit does not show yet
    fn start(game: Game, text: &str, book: Option<PriceBook>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Economy.filter");
        fs::write(&path, text).unwrap();
        let clock = TestClock(Instant::now());
        let prices = Arc::new(FakePrices {
            book: Mutex::new(book.map(Arc::new)),
            fetched_at: Mutex::default(),
            cached_at: Mutex::default(),
            open: watch::Sender::new(true),
            calls: AtomicUsize::default(),
            league: Mutex::default(),
            served: AtomicUsize::default(),
            retries: AtomicUsize::default(),
            clock,
        });
        let saved = SavedFilter::new(game, BaseTypes::baseline(game).unwrap());
        let (core, mut channels) = channels(game);
        let (edits, inbox) = filter_editor::requests();
        let (requests, received) = mpsc::channel(4);
        channels.services.filter = Some(edits.clone());
        channels.services.audit = Some(requests);
        let chosen = GamePreferences {
            filter: Some(path),
            ..GamePreferences::default()
        };
        channels
            .preferences
            .send_modify(|preferences| preferences.set_game(game, chosen));
        let editor = FilterEditor::new(channels.filter.clone(), channels.price_check.clone())
            .with_filter(saved.clone(), dir.path().join("data"))
            .with_preferences(channels.preferences.subscribe());
        let interruption = Arc::default();
        let audit = AuditService::new(
            Prices(Arc::clone(&prices)),
            AuditClock {
                clock,
                interruption: Arc::clone(&interruption),
            },
            editor.open_filters(),
            edits,
            channels.audit.clone(),
        )
        .with_filter(&saved)
        .with_preferences(channels.preferences.subscribe());
        let preferences = channels.preferences.clone();
        tokio::spawn(audit.serve(received, channels.audit_shown.clone()));
        tokio::spawn(editor.serve(inbox));
        tokio::spawn(sift_core::run(channels));
        Self {
            dir,
            game,
            core,
            preferences,
            prices,
            interruption,
            answered: 0,
        }
    }

    /// The fixtures of `game`, with its audit on screen and ready
    async fn ready(game: Game) -> (Self, Arc<Audit>) {
        let mut bench = Self::start(game, &filter(game), Some(book(game)));
        bench.show(true);
        let audit = bench.audit().await;
        (bench, audit)
    }

    fn show(&self, shown: bool) {
        self.core
            .audit_shown
            .send_replace(shown.then_some(self.game));
    }

    /// The user changes the settings of this game
    fn choose(&self, change: impl FnOnce(&mut GamePreferences)) {
        self.preferences.send_modify(|preferences| {
            let mut chosen = preferences.game(self.game).as_ref().clone();
            change(&mut chosen);
            preferences.set_game(self.game, chosen);
        });
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("Economy.filter")
    }

    fn on_disk(&self) -> String {
        fs::read_to_string(self.path()).unwrap()
    }

    fn now(&self) -> GameAudit {
        self.core.audit.borrow().get(self.game).clone()
    }

    async fn until(&mut self, fits: impl Fn(&GameAudit) -> bool + Send + Sync) -> GameAudit {
        let game = self.game;
        let found = timeout(
            Duration::from_hours(1),
            self.core.audit.wait_for(|state| fits(state.get(game))),
        )
        .await
        .map(|state| state.unwrap().get(game).clone());
        found.unwrap_or_else(|_| panic!("the audit stays at {:?}", self.now()))
    }

    /// The list once it fits the newest filter
    async fn audit(&mut self) -> Arc<Audit> {
        let state = self
            .until(|audit| list(audit).is_some() && !audit.busy)
            .await;
        list(&state).unwrap()
    }

    async fn send(&self, request: Request) {
        let command = sift_core::Command::Audit(request);
        self.core.commands.send(command).await.unwrap();
    }

    /// Apply the moves of `bases` and wait for the answer
    async fn apply(&mut self, audit: &Arc<Audit>, kind: &str, bases: &[&str]) -> GameAudit {
        self.send(Request::Apply {
            game: self.game,
            audit: Arc::clone(audit),
            kind: kind.to_owned(),
            bases: bases.iter().map(|&base| base.to_owned()).collect(),
        })
        .await;
        self.answer().await
    }

    async fn undo(&mut self) -> GameAudit {
        self.send(Request::Undo(self.game)).await;
        self.answer().await
    }

    async fn answer(&mut self) -> GameAudit {
        let before = self.answered;
        let state = self
            .until(|audit| audit.answered > before && !audit.busy)
            .await;
        self.answered = state.answered;
        state
    }

    fn edit(&self, action: FilterAction) {
        let game = self.game;
        let request = FilterRequest { game, action };
        self.core.filter_requests.push(request).unwrap();
    }

    /// Wait until the filter tab's view `fits`, which follows the audit's
    /// news of an edit a moment later
    async fn view(&mut self, fits: impl Fn(&FilterView) -> bool + Send + Sync) {
        let game = self.game;
        let views = &mut self.core.filter;
        let found = views.wait_for(|state| state.get(game).is_some_and(|view| fits(view)));
        drop(
            timeout(Duration::from_secs(5), found)
                .await
                .unwrap()
                .unwrap(),
        );
    }

    /// Save the unsaved edits and give the file's text
    async fn saved(&mut self) -> String {
        self.view(|view| view.modified).await;
        self.edit(FilterAction::Save);
        self.view(|view| !view.modified).await;
        self.on_disk()
    }
}

fn list(audit: &GameAudit) -> Option<Arc<Audit>> {
    match &audit.status {
        Status::Ready(list) => Some(Arc::clone(list)),
        _ => None,
    }
}

#[track_caller]
fn category<'a>(audit: &'a Audit, kind: &str) -> &'a Category {
    let mut categories = audit.categories.iter();
    categories
        .find(|category| category.kind == kind)
        .unwrap_or_else(|| panic!("{kind} is not offered"))
}

/// Each change as `base from>to`
fn moves(category: &Category) -> Vec<String> {
    let line = |change: &Change| format!("{} {}>{}", change.base, change.from, change.to);
    category.changes.iter().map(line).collect()
}

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build();
    runtime.unwrap().block_on(test);
}
