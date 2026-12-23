//! A running checker follows the settings and searches only when asked

use std::{
    cmp::Ordering,
    future::{Future, ready},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};

use sift_core::{
    channels,
    price_check::{
        Estimate, Failure, PriceBooks, PriceCheck, PriceCheckState, PriceChecker, Prices, Request,
        SearchTerms,
    },
    pricing::{Age, Fetched},
    settings::{Currency, GamePreferences, Preferences, Sellers},
};
use sift_game::{Game, LeagueId};
use sift_net::{HttpRequest, HttpResponse, HttpTransport, TransportError};
use sift_pricing::{CHAOS_ORB, DIVINE_ORB, PriceBook, PriceLine, Rates, Source};
use sift_trade::ListingStatus;
use tokio::{
    sync::{mpsc, watch},
    time::sleep,
};

use crate::{Fixed, NOW, active, block_on, client, data, read, standard};

/// Finds nothing and records the address and body of each search
#[derive(Clone, Default)]
struct Site(Arc<Mutex<Vec<(String, String)>>>);

impl HttpTransport for Site {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let body = String::from_utf8(request.body.unwrap_or_default()).unwrap();
        self.0.lock().unwrap().push((request.url, body));
        let headers = [
            ("X-Rate-Limit-Policy", "test"),
            ("X-Rate-Limit-Rules", "Ip"),
            ("X-Rate-Limit-Ip", "1000:10:60"),
            ("X-Rate-Limit-Ip-State", "1:10:0"),
        ];
        ready(Ok(HttpResponse {
            status: 200,
            headers: headers
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .to_vec(),
            body: br#"{"id":"q","total":0,"result":[]}"#.to_vec(),
        }))
    }
}

/// One unique at three divine orbs in Standard and at ten elsewhere
#[derive(Clone, Default)]
struct Books {
    delay: Duration,
    asked: Arc<AtomicUsize>,
}

impl PriceBooks for Books {
    async fn price_book(&self, game: Game, league: &LeagueId) -> Option<Fetched<PriceBook>> {
        self.asked.fetch_add(1, Relaxed);
        sleep(self.delay).await;
        let mut rates = Rates::new(CHAOS_ORB);
        rates.insert(DIVINE_ORB, 100.0);
        let mut book = PriceBook::new(game, league.clone(), rates);
        assert!(book.push(PriceLine {
            category: "Test".to_owned(),
            name: "Starforge".to_owned(),
            variant: Some("Infernal Sword, 6L".to_owned()),
            value: if *league == standard() { 300.0 } else { 1000.0 },
            change: None,
            volume: None,
            typical: None,
        }));
        Some(Fetched {
            value: Arc::new(book),
            source: Source::PoeNinja,
            fetched_at: NOW,
            age: Age::Fresh,
        })
    }
}

/// A served checker that follows `preferences`
struct Bench {
    checker: Arc<PriceChecker<Site, Fixed, Books>>,
    site: Site,
    preferences: watch::Sender<Preferences>,
    requests: mpsc::Sender<Request>,
    state: watch::Receiver<PriceCheckState>,
}

impl Bench {
    fn start(chosen: GamePreferences) -> Self {
        Self::with_books(chosen, Books::default())
    }

    fn with_books(chosen: GamePreferences, books: Books) -> Self {
        let (handle, core) = channels(Game::Poe1);
        let site = Site::default();
        let preferences = watch::Sender::new(poe1(chosen));
        let checker = PriceChecker::new(core.price_check, Fixed)
            .with_preferences(preferences.subscribe())
            .with_books(books)
            .with_game(data(Game::Poe1), client(site.clone(), Game::Poe1));
        let checker = Arc::new(checker);
        let (requests, receiver) = mpsc::channel(4);
        tokio::spawn({
            let checker = Arc::clone(&checker);
            async move { checker.serve(receiver).await }
        });
        Self {
            checker,
            site,
            preferences,
            requests,
            state: handle.price_check,
        }
    }

    async fn check(&self) -> Arc<PriceCheck> {
        let text = read("../sift-item/tests/fixtures/poe1/unique-two-hand-sword-basic.txt");
        self.checker.check(Game::Poe1, &text).await.unwrap();
        active(&self.state)
    }

    /// Change the settings and wait until everything they start is done
    async fn choose(&self, chosen: GamePreferences) -> Arc<PriceCheck> {
        self.preferences.send_replace(poe1(chosen));
        self.settle().await
    }

    async fn search_again(&self) -> Arc<PriceCheck> {
        self.search().await;
        self.settle().await
    }

    /// Search again and go on before anything arrives
    async fn search(&self) {
        let shown = active(&self.state);
        let search = Request::Search {
            check: shown.id,
            query: shown.card.query.clone(),
        };
        self.requests.send(search).await.unwrap();
    }

    async fn settle(&self) -> Arc<PriceCheck> {
        sleep(Duration::from_secs(5)).await;
        active(&self.state)
    }

    fn sent(&self) -> Vec<(String, String)> {
        self.site.0.lock().unwrap().clone()
    }
}

fn poe1(chosen: GamePreferences) -> Preferences {
    let mut preferences = Preferences::default();
    preferences.set_game(Game::Poe1, chosen);
    preferences
}

fn league(name: &str) -> GamePreferences {
    GamePreferences {
        league: LeagueId(name.to_owned()),
        ..GamePreferences::default()
    }
}

#[track_caller]
fn assert_price(check: &PriceCheck, amount: f64, currency: &str) {
    let price = check.estimate.as_ref().map(Estimate::price).unwrap();
    assert_eq!(price.amount.total_cmp(&amount), Ordering::Equal);
    assert_eq!(price.currency.as_str(), currency);
}

#[test]
fn a_new_league_waits_for_the_next_search() {
    block_on(async {
        let bench = Bench::start(GamePreferences::default());
        let before = bench.check().await;
        assert_eq!(before.league, standard());
        assert_price(&before, 3.0, DIVINE_ORB);

        let chosen = bench.choose(league("Keepers")).await;
        assert_eq!(bench.sent().len(), 1, "changing the league asks nothing");
        assert_eq!(chosen.terms.league.0, "Keepers");
        assert_eq!(chosen.league, standard(), "the prices are still from there");
        assert_eq!(chosen.prices, before.prices);
        assert_price(&chosen, 3.0, DIVINE_ORB);

        let after = bench.search_again().await;
        assert_eq!(after.id, before.id, "the card stays");
        assert_eq!(after.league.0, "Keepers");
        assert_price(&after, 10.0, DIVINE_ORB);
        let sent = bench.sent();
        assert_eq!(sent.len(), 2);
        assert!(sent[1].0.ends_with("/search/Keepers"), "{}", sent[1].0);

        assert_eq!(bench.check().await.league.0, "Keepers", "new checks too");
    });
}

#[test]
fn sellers_apply_to_the_next_search() {
    block_on(async {
        let bench = Bench::start(GamePreferences::default());
        let before = bench.check().await;
        assert_eq!(before.searched.status, ListingStatus::Available);
        let chosen = bench
            .choose(GamePreferences {
                sellers: Sellers::All,
                ..GamePreferences::default()
            })
            .await;
        assert_eq!(chosen.terms.status, ListingStatus::Any);
        assert_eq!(bench.sent().len(), 1);

        // Even if the card still sends what it showed before
        let after = bench.search_again().await;
        assert_eq!(after.searched.status, ListingStatus::Any);
        assert_eq!(bench.sent()[1].1, after.searched.to_body().unwrap());
        let next = bench.check().await;
        assert_eq!(next.card.query.status, ListingStatus::Any);
        assert_eq!(bench.sent()[2].1, next.searched.to_body().unwrap());
    });
}

#[test]
fn the_currency_changes_on_the_shown_estimate() {
    block_on(async {
        let bench = Bench::start(GamePreferences::default());
        let shown = bench.check().await;
        assert_price(&shown, 3.0, DIVINE_ORB);
        let base = GamePreferences {
            currency: Currency::Base,
            ..GamePreferences::default()
        };
        let shown = bench.choose(base).await;
        assert_price(&shown, 300.0, CHAOS_ORB);
        let shown = bench.check().await;
        assert_price(&shown, 300.0, CHAOS_ORB);
        assert_eq!(bench.sent().len(), 2, "one search per check");
    });
}

#[test]
fn a_league_that_ended_is_never_searched() {
    block_on(async {
        let ended = GamePreferences {
            league_ended: true,
            ..league("Keepers")
        };
        let books = Books::default();
        let bench = Bench::with_books(ended, books.clone());
        let check = bench.check().await;
        assert_eq!(check.league.0, "Keepers", "it is not replaced");
        assert_eq!(check.prices, Prices::Failed(Failure::LeagueEnded));
        assert_eq!(bench.search_again().await.prices, check.prices);
        assert_eq!(bench.sent().len(), 0);
        assert_eq!(books.asked.load(Relaxed), 0, "nor is it estimated");

        bench.choose(GamePreferences::default()).await;
        let after = bench.search_again().await;
        assert!(matches!(after.prices, Prices::Listed(_)));
        assert_eq!(bench.sent().len(), 1);
        assert_price(&after, 3.0, DIVINE_ORB);
    });
}

#[test]
fn a_slow_estimate_survives_another_search() {
    block_on(async {
        let delay = Duration::from_secs(4);
        let books = Books {
            delay,
            ..Books::default()
        };
        let bench = Bench::with_books(GamePreferences::default(), books.clone());
        let before = bench.check().await;
        assert_price(&before, 3.0, DIVINE_ORB);
        bench.choose(league("Keepers")).await;
        for _ in 0..3 {
            bench.search().await;
            sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(active(&bench.state).estimate, None);
        let after = bench.settle().await;
        assert_price(&after, 10.0, DIVINE_ORB);
        assert_eq!(books.asked.load(Relaxed), 2, "one lookup per league");
    });
}

#[test]
fn other_settings_leave_the_card_alone() {
    block_on(async {
        let bench = Bench::start(GamePreferences::default());
        let before = bench.check().await;
        let mut state = bench.state.clone();
        state.mark_unchanged();
        let larger = GamePreferences {
            size: 125.into(),
            ..GamePreferences::default()
        };
        assert_eq!(bench.choose(larger).await, before);
        assert!(!state.has_changed().unwrap(), "nothing is published");
        assert_eq!(before.terms, SearchTerms::from(&GamePreferences::default()));
    });
}
