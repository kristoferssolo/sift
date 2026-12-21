//! Each source through the service: URLs, merging, hour selection, fallback
//! and league rollover
use sift_core::pricing::{Age, PricingError};
use sift_game::{Game, LeagueId};
use sift_pricing::{CHAOS_ORB, DIVINE_ORB, EXALTED_ORB, LeagueChoice, LeagueSelection, Source};

use crate::{Harness, NINJA_POE1, Replay, names, ok, runtime};

const EXCHANGE_POE1_15: &str = "https://web.poecdn.com/api/currency-exchange/1797865200";
const EXCHANGE_POE1_16: &str = "https://web.poecdn.com/api/currency-exchange/1797868800";
const EXCHANGE_POE2_15: &str = "https://web.poecdn.com/api/currency-exchange/poe2/1797865200";
const LEAGUES_POE1: &str = "https://www.pathofexile.com/api/trade/data/leagues";
const LEAGUES_POE2: &str = "https://www.pathofexile.com/api/trade2/data/leagues";

fn ninja_poe2(category: &str) -> String {
    format!(
        "https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Conquerors%20of%20Wraeclast&type={category}"
    )
}

fn wraeclast() -> LeagueId {
    LeagueId("Conquerors of Wraeclast".to_owned())
}

#[test]
fn a_poe2_price_book_merges_every_category() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(&ninja_poe2("Currency"), "ninja-poe2-currency.json"),
            ok(&ninja_poe2("Essences"), "ninja-poe2-essences.json"),
            ok(&ninja_poe2("Runes"), "ninja-poe2-runes.json"),
        ]);
        let service = harness.service(&replay).await;
        let book = service.price_book(Game::Poe2, &wraeclast()).await.unwrap();
        assert_eq!(book.source, Source::PoeNinja);
        assert_eq!(book.value.base().as_str(), DIVINE_ORB);
        assert_eq!(book.value.lines().len(), 24);
        assert!(book.value.estimate("Adept Rune", None).is_some());
        assert_eq!(replay.urls().len(), 3);
        // Merged books come from the cached parts on the next call
        assert_eq!(
            service
                .price_book(Game::Poe2, &wraeclast())
                .await
                .unwrap()
                .value,
            book.value
        );
        assert_eq!(replay.urls().len(), 3);
    });
}

#[test]
fn exchange_rates_use_the_newest_published_hour() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(EXCHANGE_POE1_15, "exchange-poe1-1797865200.json"),
            ok(EXCHANGE_POE1_16, "exchange-poe1-1797868800.json"),
            ok(EXCHANGE_POE1_16, "exchange-poe1-1797868800.json"),
        ]);
        let service = harness
            .service(&replay)
            .await
            .with_item_names(Game::Poe1, names(Game::Poe1));
        let covens = LeagueId("Covens".to_owned());

        let rates = service.exchange_rates(Game::Poe1, &covens).await.unwrap();
        assert_eq!(rates.source, Source::CurrencyExchange);
        assert_eq!(rates.value.base().as_str(), CHAOS_ORB);
        assert!((rates.value.value(DIVINE_ORB).unwrap() - 235.0).abs() < 1e-9);

        // At 17:10 the 16:00 hour is still unpublished: the 15:00 hour stays
        // in use without another request for it
        harness.clock.advance(50 * 60);
        let rates = service.exchange_rates(Game::Poe1, &covens).await.unwrap();
        assert!(rates.value.value(DIVINE_ORB).is_some());
        assert_eq!(replay.urls(), [EXCHANGE_POE1_15, EXCHANGE_POE1_16]);
        // Within the five minute retry nothing more is sent, then one retry
        harness.clock.advance(60);
        service.exchange_rates(Game::Poe1, &covens).await.unwrap();
        assert_eq!(replay.urls().len(), 2);
        harness.clock.advance(5 * 60);
        service.exchange_rates(Game::Poe1, &covens).await.unwrap();
        assert_eq!(replay.urls().len(), 3);
    });
}

#[test]
fn poe2_exchange_rates_are_in_exalted_orbs() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(EXCHANGE_POE2_15, "exchange-poe2-1797865200.json")]);
        let service = harness
            .service(&replay)
            .await
            .with_item_names(Game::Poe2, names(Game::Poe2));
        let rates = service
            .exchange_rates(Game::Poe2, &wraeclast())
            .await
            .unwrap();
        assert_eq!(rates.value.base().as_str(), EXALTED_ORB);
        assert!((rates.value.value(DIVINE_ORB).unwrap() - 300.0).abs() < 1e-9);
    });
}

#[test]
fn currency_rates_fall_back_to_poe_ninja() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![ok(NINJA_POE1, "ninja-poe1-dense.json")]);
        // Without item names the exchange digest cannot be read
        let service = harness.service(&replay).await;
        let covens = LeagueId("Covens".to_owned());
        assert!(matches!(
            service.exchange_rates(Game::Poe1, &covens).await,
            Err(PricingError::NoItemNames(Game::Poe1))
        ));
        let rates = service.currency_rates(Game::Poe1, &covens).await.unwrap();
        assert_eq!(rates.source, Source::PoeNinja);
        assert_eq!(rates.value.value(DIVINE_ORB), Some(235.0));
    });
}

#[test]
fn leagues_roll_over_when_the_list_changes() {
    runtime().block_on(async {
        let harness = Harness::new();
        let replay = Replay::new(vec![
            ok(LEAGUES_POE1, "leagues-poe1.json"),
            ok(LEAGUES_POE1, "leagues-poe1-after-covens.json"),
            ok(LEAGUES_POE2, "leagues-poe2.json"),
        ]);
        let service = harness.service(&replay).await;
        service.select_league(
            Game::Poe1,
            LeagueSelection::new(LeagueChoice::Fixed(LeagueId("Hardcore Covens".to_owned()))),
        );
        let resolved = service.league(Game::Poe1).await.unwrap();
        assert_eq!(
            (resolved.league.id.0.as_str(), resolved.rollover),
            ("Hardcore Covens", None)
        );

        // An hour later the list revalidates in the background
        harness.clock.advance(3601);
        let stale = service.leagues(Game::Poe1).await.unwrap();
        assert_eq!(stale.age, Age::Stale);
        while service.leagues(Game::Poe1).await.unwrap().age == Age::Stale {
            tokio::task::yield_now().await;
        }
        let rolled = service.league(Game::Poe1).await.unwrap();
        assert_eq!(rolled.league.id.0, "Hardcore");
        assert_eq!(rolled.rollover.unwrap().from.0, "Hardcore Covens");
        assert_eq!(
            service.league_selection(Game::Poe1).last.as_deref(),
            Some("Hardcore")
        );

        // Each game keeps its own selection
        let poe2 = service.league(Game::Poe2).await.unwrap();
        assert_eq!(poe2.league.id, wraeclast());
        assert_eq!(replay.urls(), [LEAGUES_POE1, LEAGUES_POE1, LEAGUES_POE2]);
    });
}
