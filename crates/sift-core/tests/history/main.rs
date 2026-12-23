//! Price checks recorded in a temporary `state.db` and opened again, through
//! the real checker over a scripted trade site
#![cfg(test)]

mod recording;
mod reopening;

use std::{
    cmp::Ordering,
    fs,
    future::{Future, ready},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering as Memory},
    },
    time::Duration,
};

use sift_core::{
    Command, CoreHandle, UnixClock, channels,
    history::{Checks, HistoryService, HistoryState, PastCheck, Request, recorder},
    price_check::{
        CheckError, CheckId, GameData, PriceBooks, PriceCheck, PriceCheckState, PriceChecker,
        Prices, Request as PriceRequest,
    },
    pricing::{Age, Fetched, WallClock},
    run,
    settings::Preferences,
};
use sift_game::{Game, LeagueId};
use sift_net::{
    HttpRequest, HttpResponse, HttpTransport, Method, TokioClock, TradeClient, TransportError,
};
use sift_pricing::{PriceBook, PriceLine, Rates, Source};
use sift_store::State;
use sift_trade::{RateLimiter, TradeApi};
use tempfile::TempDir;
use tokio::{
    runtime::Builder,
    sync::{Semaphore, mpsc, watch},
    task::JoinHandle,
    time::timeout,
};

/// 2026-12-21 16:20 UTC
const NOW: u64 = 1_797_870_000;

fn block_on(future: impl Future<Output = ()>) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(future);
}

/// A rare ring with this name
fn ring(name: &str) -> String {
    format!(
        "Item Class: Rings\nRarity: Rare\n{name}\nTwo-Stone Ring\n--------\nItem Level: 84\n--------\n+42 to maximum Life\n"
    )
}

/// A unique that [`Books`] prices
fn starforge() -> String {
    let path = "/../sift-item/tests/fixtures/poe1/unique-two-hand-sword-basic.txt";
    fs::read_to_string(format!("{}{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// How the trade site answers the next searches
#[derive(Clone, Copy)]
enum Reply {
    /// One listing at this many chaos orbs
    Listed(f64),
    /// The same, once [`Bench::release`] allows it
    Held(f64),
    /// Ten listings that are gone, and one at this many chaos orbs on the
    /// second page
    Paged(f64),
    Nothing,
    Broken,
}

/// A limit no test reaches, so that nothing waits for the default one
const RATE_LIMIT: [(&str, &str); 4] = [
    ("X-Rate-Limit-Policy", "test"),
    ("X-Rate-Limit-Rules", "Ip"),
    ("X-Rate-Limit-Ip", "1000:10:60"),
    ("X-Rate-Limit-Ip-State", "1:10:0"),
];

/// The trade site: counts what it is asked
#[derive(Clone)]
struct Site {
    reply: Arc<Mutex<Reply>>,
    gate: Arc<Semaphore>,
    requests: Arc<AtomicUsize>,
}

impl HttpTransport for Site {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.requests.fetch_add(1, Memory::Relaxed);
        let reply = *self.reply.lock().unwrap();
        if let Reply::Held(_) = reply {
            self.gate.acquire().await.unwrap().forget();
        }
        let search = request.method == Method::Post;
        let (status, body) = match reply {
            Reply::Broken => (500, "{}".to_owned()),
            Reply::Nothing => (200, r#"{"id":"q","total":0,"result":[]}"#.to_owned()),
            Reply::Listed(_) | Reply::Held(_) if search => {
                (200, r#"{"id":"q","total":1,"result":["a"]}"#.to_owned())
            }
            Reply::Paged(_) if search => {
                let ids: Vec<_> = (0..11).map(|id| format!(r#""{id}""#)).collect();
                let ids = ids.join(",");
                let body = format!(r#"{{"id":"q","total":11,"result":[{ids}]}}"#);
                (200, body)
            }
            Reply::Paged(_) if request.url.contains(',') => {
                (200, r#"{"result":[null,null]}"#.to_owned())
            }
            Reply::Listed(amount) | Reply::Held(amount) | Reply::Paged(amount) => (
                200,
                format!(
                    r#"{{"result":[{{"id":"a","listing":{{"indexed":"2026-12-21T16:00:00Z","price":{{"type":"~price","amount":{amount},"currency":"chaos"}},"account":{{"name":"s#1","online":null}}}},"item":{{"typeLine":"Ring","ilvl":84,"identified":true}}}}]}}"#
                ),
            ),
        };
        Ok(HttpResponse {
            status,
            headers: RATE_LIMIT
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .to_vec(),
            body: body.into_bytes(),
        })
    }
}

/// Prices of one unique
struct Books;

impl PriceBooks for Books {
    fn price_book(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> impl Future<Output = Option<Fetched<PriceBook>>> + Send {
        let mut book = PriceBook::new(game, league.clone(), Rates::new("Chaos Orb"));
        assert!(book.push(PriceLine {
            category: "Test".to_owned(),
            name: "Starforge".to_owned(),
            variant: Some("Infernal Sword, 6L".to_owned()),
            value: 705.0,
            change: None,
            volume: None,
            typical: None,
        }));
        ready(Some(Fetched {
            value: Arc::new(book),
            source: Source::PoeNinja,
            fetched_at: NOW,
            age: Age::Fresh,
        }))
    }
}

#[derive(Clone)]
struct Time(Arc<AtomicU64>);

impl WallClock for Time {
    fn unix_now(&self) -> u64 {
        self.0.load(Memory::Relaxed)
    }
}

struct Bench {
    store: State,
    core: CoreHandle,
    checker: Arc<PriceChecker<Site, Time, Books>>,
    site: Site,
    time: Time,
    dir: TempDir,
    service: JoinHandle<()>,
    preferences: watch::Sender<Preferences>,
}

impl Bench {
    async fn start() -> Self {
        Self::start_with(|_| ready(())).await
    }

    /// Start after `prepare` has had the store
    async fn start_with<F: Future<Output = ()>>(prepare: impl FnOnce(State) -> F) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::in_dir(dir, prepare).await
    }

    async fn in_dir<F: Future<Output = ()>>(
        dir: TempDir,
        prepare: impl FnOnce(State) -> F,
    ) -> Self {
        let store = State::open(dir.path()).await.unwrap();
        prepare(store.clone()).await;
        let time = Time(Arc::new(AtomicU64::new(NOW)));
        let site = Site {
            reply: Arc::new(Mutex::new(Reply::Listed(5.0))),
            gate: Arc::new(Semaphore::new(0)),
            requests: Arc::default(),
        };
        let (core, mut channels) = channels(Game::Poe1);
        let (recorder, events) = recorder();
        let limiter = RateLimiter::new(TokioClock);
        let client = TradeClient::new(site.clone(), TradeApi::new(Game::Poe1), limiter);
        let checker = PriceChecker::new(channels.price_check.clone(), time.clone())
            .with_history(recorder)
            .with_preferences(channels.preferences.subscribe())
            .with_books(Books)
            .with_game(GameData::baseline(Game::Poe1).unwrap(), client);
        let checker = Arc::new(checker);
        let preferences = channels.preferences.clone();
        let (prices, price_requests) = mpsc::channel(4);
        let (requests, inbox) = mpsc::channel(4);
        channels.services.prices = Some(prices.clone());
        channels.services.history = Some(requests);
        let clock = UnixClock::new(time.clone());
        let service = HistoryService::new(channels.history.clone(), &store, prices, clock);
        let service = tokio::spawn(service.serve(events, inbox));
        tokio::spawn({
            let checker = Arc::clone(&checker);
            async move { checker.serve(price_requests).await }
        });
        tokio::spawn(run(channels));
        Self {
            store,
            core,
            checker,
            site,
            time,
            dir,
            service,
            preferences,
        }
    }

    /// Quit as the app does and start again on the same files
    async fn restart(self) -> Self {
        let Self {
            core,
            service,
            store,
            dir,
            ..
        } = self;
        drop(core);
        service.await.unwrap();
        store.close().await.unwrap();
        Self::in_dir(dir, |_| ready(())).await
    }

    /// How the site answers from now on
    fn reply(&self, reply: Reply) {
        *self.site.reply.lock().unwrap() = reply;
    }

    /// Let one held search and its fetch through
    fn release(&self) {
        self.site.gate.add_permits(2);
    }

    /// How many requests the site got
    fn requests(&self) -> usize {
        self.site.requests.load(Memory::Relaxed)
    }

    fn advance(&self, seconds: u64) {
        self.time.0.fetch_add(seconds, Memory::Relaxed);
    }

    /// Check a copied item and wait for its prices
    async fn check(&self, text: &str) {
        self.start_check(text).await.unwrap().unwrap();
    }

    /// Check a copied item, as the hotkey does
    fn start_check(&self, text: &str) -> JoinHandle<Result<CheckId, CheckError>> {
        let checker = Arc::clone(&self.checker);
        let text = text.to_owned();
        tokio::spawn(async move { checker.check(Game::Poe1, &text).await })
    }

    fn active(&self) -> Arc<PriceCheck> {
        match &*self.core.price_check.borrow() {
            PriceCheckState::Active(check) => Arc::clone(check),
            PriceCheckState::Idle => panic!("no check yet"),
        }
    }

    /// The first check that `fits`
    async fn until_check(
        &mut self,
        fits: impl Fn(&PriceCheck) -> bool + Send + Sync,
    ) -> Arc<PriceCheck> {
        let fits = |state: &PriceCheckState| match state {
            PriceCheckState::Active(check) => fits(check),
            PriceCheckState::Idle => false,
        };
        let found = timeout(
            Duration::from_secs(10),
            self.core.price_check.wait_for(fits),
        );
        drop(found.await.expect("the check arrives").unwrap());
        self.active()
    }

    /// Press Search and wait for the answer
    async fn search_again(&mut self) {
        let before = self.active();
        let request = PriceRequest::Search {
            check: before.id,
            query: before.card.query.clone(),
        };
        self.send(Command::Prices(request)).await;
        self.until_check(|check| check.search > before.search && check.prices != Prices::Loading)
            .await;
    }

    async fn send(&self, command: Command) {
        self.core.commands.send(command).await.unwrap();
    }

    async fn ask(&self, request: Request) {
        self.send(Command::History(request)).await;
    }

    fn history(&self) -> HistoryState {
        self.core.history.borrow().clone()
    }

    /// The first history that `fits`
    async fn until(&mut self, fits: impl Fn(&HistoryState) -> bool + Send) -> HistoryState {
        let found = timeout(Duration::from_secs(10), self.core.history.wait_for(fits));
        found.await.expect("the history arrives").unwrap().clone()
    }

    /// Long enough for everything asked so far to finish
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

fn entries(state: &HistoryState, game: Game) -> &[PastCheck] {
    match state.checks(game) {
        Checks::Ready(checks) => checks,
        Checks::Loading | Checks::Failed => &[],
    }
}

/// A check's name and price, which starts with `~` if it is an estimate
fn row(check: &PastCheck) -> (String, Option<String>) {
    let price = check.price.as_ref().map(|price| {
        let mark = if price.estimated { "~" } else { "" };
        assert_eq!(
            price.amount.fract().total_cmp(&0.0),
            Ordering::Equal,
            "whole amounts only"
        );
        format!("{mark}{} {}", price.amount, price.currency)
    });
    (check.name.clone(), price)
}
