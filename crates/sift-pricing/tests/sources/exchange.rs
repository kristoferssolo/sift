//! The Currency Exchange digest, built from GGG's documented response shape
use sift_game::{Game, LeagueId};
use sift_pricing::{
    CHAOS_ORB, CurrencyName, DIVINE_ORB, Digest, EXALTED_ORB, ExchangeFeed, Feed, ItemNames,
    ParseError, Price, Source,
};

use crate::fixture;

/// Hour the digest fixtures describe: 2026-12-21 15:00 UTC
const HOUR: u64 = 1_797_865_200;

fn names(game: Game) -> ItemNames {
    ItemNames::from_tables(&sift_data::baseline(game).unwrap())
}

fn close(actual: Option<f64>, expected: f64) {
    let actual = actual.unwrap_or_else(|| panic!("expected {expected}, got nothing"));
    assert!(
        (actual - expected).abs() < 1e-9 * expected,
        "{actual} != {expected}"
    );
}

#[test]
fn game_data_names_the_exchange_currencies() {
    let poe1 = names(Game::Poe1);
    for (id, name) in [
        ("Metadata/Items/Currency/CurrencyRerollRare", CHAOS_ORB),
        ("Metadata/Items/Currency/CurrencyModValues", DIVINE_ORB),
        (
            "Metadata/Items/Currency/CurrencyUpgradeToRare",
            "Orb of Alchemy",
        ),
        (
            "Metadata/Items/Currency/CurrencyDuplicate",
            "Mirror of Kalandra",
        ),
    ] {
        assert_eq!(poe1.name(id), Some(name));
        assert_eq!(poe1.id(name), Some(id));
    }
    let poe2 = names(Game::Poe2);
    assert_eq!(
        poe2.id(EXALTED_ORB),
        Some("Metadata/Items/Currency/CurrencyAddModToRare")
    );
    assert_eq!(
        poe2.id(DIVINE_ORB),
        Some("Metadata/Items/Currency/CurrencyModValues")
    );
}

#[test]
fn poe1_rates_follow_volume_weighted_markets() {
    let feed = ExchangeFeed::new(Game::Poe1, HOUR);
    assert_eq!(feed.source(), Source::CurrencyExchange);
    let digest = feed
        .parse(&fixture("exchange-poe1-1797865200.json"))
        .unwrap();
    assert!(feed.is_cacheable(&digest));
    let rates = digest
        .rates(
            &LeagueId("Covens".to_owned()),
            &CurrencyName::from(CHAOS_ORB),
            &names(Game::Poe1),
        )
        .unwrap();
    close(rates.value(DIVINE_ORB), 235.0);
    close(rates.value("Orb of Alchemy"), 10_000.0 / 150_000.0);
    // Two steps away: mirror to divine to chaos
    close(rates.value("Mirror of Kalandra"), 1300.0 * 235.0);
    // No volume: the geometric mean of the lowest and highest ratios
    close(rates.value("Orb of Annulment"), 120.0_f64.sqrt());
    // The unnamed currency and the other league's market are left out
    assert_eq!(rates.len(), 5);
    let divines = rates
        .convert(&Price::new(940.0, CHAOS_ORB), DIVINE_ORB)
        .unwrap();
    close(Some(divines.amount), 4.0);

    let standard = digest
        .rates(
            &LeagueId("Standard".to_owned()),
            &CurrencyName::from(CHAOS_ORB),
            &names(Game::Poe1),
        )
        .unwrap();
    close(standard.value(DIVINE_ORB), 150.0);
    let empty = digest
        .rates(
            &LeagueId("Mirage".to_owned()),
            &CurrencyName::from(CHAOS_ORB),
            &names(Game::Poe1),
        )
        .unwrap();
    assert!(empty.is_empty());
}

#[test]
fn poe2_rates_use_the_poe2_realm() {
    let feed = ExchangeFeed::new(Game::Poe2, HOUR);
    assert_eq!(
        feed.url(),
        "https://web.poecdn.com/api/currency-exchange/poe2/1797865200"
    );
    let digest = feed
        .parse(&fixture("exchange-poe2-1797865200.json"))
        .unwrap();
    let rates = digest
        .rates(
            &LeagueId("Conquerors of Wraeclast".to_owned()),
            &CurrencyName::from(EXALTED_ORB),
            &names(Game::Poe2),
        )
        .unwrap();
    close(rates.value(DIVINE_ORB), 300.0);
    close(rates.value(CHAOS_ORB), 300.0 / 26.0);
}

#[test]
fn the_end_of_the_stream_is_not_cacheable() {
    let feed = ExchangeFeed::new(Game::Poe1, HOUR + 3600);
    let digest = feed
        .parse(&fixture("exchange-poe1-1797868800.json"))
        .unwrap();
    assert_eq!(digest.markets.len(), 0);
    assert!(!digest.covers(feed.hour()));
    assert!(!feed.is_cacheable(&digest));
}

#[test]
fn an_unknown_base_has_no_rates_and_bad_bodies_fail() {
    let digest = Digest::parse(&fixture("exchange-poe1-1797865200.json")).unwrap();
    let rates = digest.rates(
        &LeagueId("Covens".to_owned()),
        &CurrencyName::from("Not An Item"),
        &names(Game::Poe1),
    );
    assert!(rates.is_none());
    assert!(matches!(
        Digest::parse(b"{\"markets\":[]}"),
        Err(ParseError::Json(_))
    ));
}
