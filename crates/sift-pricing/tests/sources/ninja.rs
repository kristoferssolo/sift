//! poe.ninja overviews recorded live with the Sift User-Agent
use sift_game::{Game, LeagueId};
use sift_pricing::{
    CHAOS_ORB, DIVINE_ORB, EXALTED_ORB, ExchangeCategory, Feed, NinjaFeed, ParseError, Price,
    Source,
};

use crate::{fixture, summary};

fn poe2(category: ExchangeCategory) -> NinjaFeed {
    NinjaFeed::Poe2 {
        league: LeagueId("Conquerors of Wraeclast".to_owned()),
        category,
    }
}

#[test]
fn poe1_dense_overview_prices_every_category_in_chaos() {
    let feed = NinjaFeed::Poe1 {
        league: LeagueId("Covens".to_owned()),
    };
    assert_eq!(feed.source(), Source::PoeNinja);
    let book = feed.parse(&fixture("ninja-poe1-dense.json")).unwrap();
    assert_eq!(book.game(), Game::Poe1);
    assert_eq!(book.base().as_str(), CHAOS_ORB);
    assert_eq!(book.rates().value(DIVINE_ORB), Some(235.0));
    assert_eq!(
        book.estimate("Kingmaker", Some("Despot Axe, 6L")),
        Some(Price::new(36660.0, CHAOS_ORB))
    );
    // Currency and fragments appear in both lists but count once
    assert_eq!(book.named("Divine Orb").count(), 1);
    assert_eq!(book.named("Awakening Fragment").count(), 1);
    insta::assert_snapshot!("poe1-dense", summary(&book));
}

#[test]
fn poe2_exchange_overviews_price_in_divines_and_merge() {
    let mut book = poe2(ExchangeCategory::Currency)
        .parse(&fixture("ninja-poe2-currency.json"))
        .unwrap();
    assert_eq!(book.game(), Game::Poe2);
    assert_eq!(book.base().as_str(), DIVINE_ORB);
    // Line values win over the overview's core rates
    assert_eq!(book.rates().value(EXALTED_ORB), Some(0.003_366));
    let exalted = book
        .rates()
        .convert(&Price::new(1.0, DIVINE_ORB), EXALTED_ORB)
        .unwrap();
    assert!((exalted.amount - 297.1).abs() < 0.1, "{exalted:?}");
    insta::assert_snapshot!("poe2-currency", summary(&book));

    for (category, name) in [
        (ExchangeCategory::Essences, "ninja-poe2-essences.json"),
        (ExchangeCategory::Runes, "ninja-poe2-runes.json"),
    ] {
        let other = poe2(category).parse(&fixture(name)).unwrap();
        // Item categories still carry the core currencies
        assert!(other.rates().value(CHAOS_ORB).is_some());
        insta::assert_snapshot!(
            format!("poe2-{}", category.as_str().to_lowercase()),
            summary(&other)
        );
        assert!(book.merge(other));
    }
    assert_eq!(book.lines().len(), 8 + 8 + 8);
    assert!(book.estimate("Essence of Delirium", None).is_some());
}

#[test]
fn an_overview_without_its_primary_currency_is_rejected() {
    let body = br#"{"core":{"items":[],"rates":{},"primary":"divine"},"lines":[],"items":[]}"#;
    assert!(matches!(
        poe2(ExchangeCategory::Currency).parse(body),
        Err(ParseError::UnknownPrimary(primary)) if primary == "divine"
    ));
}

#[test]
fn malformed_lines_are_skipped_and_malformed_documents_fail() {
    let feed = NinjaFeed::Poe1 {
        league: LeagueId("Covens".to_owned()),
    };
    let body = br#"{"currencyOverviews":[{"type":"Currency","lines":[
        {"name":"Chaos Orb","chaos":1},
        {"name":"Broken Orb","chaos":-3},
        {"name":"Zero Orb","chaos":0}
    ]}]}"#;
    let book = feed.parse(body).unwrap();
    assert_eq!(book.lines().len(), 1);
    assert_eq!(book.rates().len(), 1);
    assert!(matches!(feed.parse(b"42"), Err(ParseError::Json(_))));
    assert!(matches!(feed.parse(b"<html>"), Err(ParseError::Json(_))));
}
