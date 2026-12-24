//! Price checks and loot filters for the window tests

pub mod audit;
pub mod filter;
pub mod history;
pub mod keys;
pub mod regex;
pub mod screen;
pub mod settings;
pub mod sweep;

use std::sync::{Arc, LazyLock};

use sift_core::{
    price_check::{
        CheckId, Estimate, GameData, More, PriceCheck, PriceCheckState, Prices, Results, SearchId,
        SearchTerms,
    },
    settings::{Currency, GamePreferences},
};
use sift_filter::Document;
use sift_game::{Game, LeagueId};
use sift_pricing::Price;
use sift_trade::{FetchResult, Listing};

const REGALIA: &str =
    include_str!("../../../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt");
const CUIRASS: &str =
    include_str!("../../../sift-item/tests/fixtures/poe2/ee2-armour-high-value-rare-item.txt");

/// 2026-12-21 16:20 UTC
pub const NOW: u64 = 1_797_870_000;

static POE1: LazyLock<GameData> = LazyLock::new(|| load(Game::Poe1));
static POE2: LazyLock<GameData> = LazyLock::new(|| load(Game::Poe2));

fn load(game: Game) -> GameData {
    let filter = Document::parse("Show\n", game);
    GameData::baseline(game).unwrap().with_filter(filter)
}

/// The data of `game` with a filter that shows everything, loaded once
#[must_use]
pub fn data(game: Game) -> &'static GameData {
    match game {
        Game::Poe1 => &POE1,
        Game::Poe2 => &POE2,
    }
}

/// A check of a body armour of `game` that has `prices`
///
/// # Panics
///
/// Panics when the fixture item no longer parses.
#[must_use]
pub fn check(id: u64, game: Game, prices: Prices) -> PriceCheck {
    let text = match game {
        Game::Poe1 => REGALIA,
        Game::Poe2 => CUIRASS,
    };
    let card = data(game).prepare(text).unwrap();
    PriceCheck {
        id: CheckId(id),
        league: LeagueId("Standard".to_owned()),
        terms: SearchTerms::from(&GamePreferences::default()),
        searched: card.query.clone(),
        card,
        estimate: Some(Estimate {
            base: Price::new(38.0, "Chaos Orb"),
            divine: None,
            currency: Currency::default(),
            credit: "poe.ninja",
        }),
        reopened: None,
        search: SearchId(id),
        prices,
    }
}

#[must_use]
pub fn active(check: PriceCheck) -> PriceCheckState {
    PriceCheckState::Active(Arc::new(check))
}

/// Ten listings of forty, with more to load
#[must_use]
pub fn listed() -> Prices {
    Prices::Listed(Results {
        total: 40,
        inexact: false,
        listings: listings(),
        more: More::Available,
    })
}

/// Ten listings, one to ten hours old; every third is an instant buyout
/// without a whisper
fn listings() -> Vec<Listing> {
    let hours = (6..=15).rev().enumerate();
    let entries: Vec<String> = hours.map(|(index, hour)| entry(index, hour)).collect();
    let body = format!(r#"{{"result":[{}]}}"#, entries.join(","));
    let fetched = FetchResult::parse(200, body.as_bytes()).unwrap();
    assert!(fetched.invalid.is_empty(), "{:?}", fetched.invalid);
    fetched.listings
}

/// Listing `index`, listed on the day of [`NOW`] at 20 past `hour`
fn entry(index: usize, hour: u32) -> String {
    let whisper = if index % 3 == 2 {
        "null".to_owned()
    } else {
        format!(r#""@DemoSeller{index} Hi, I would like to buy your Dusk Ward""#)
    };
    format!(
        r#"{{
            "id": "listing{index}",
            "listing": {{
                "indexed": "2026-12-21T{hour:02}:20:00Z",
                "price": {{"type": "~price", "amount": 3{index}, "currency": "chaos"}},
                "account": {{"name": "seller-{index}#000{index}", "online": {{"league": "Standard"}}}},
                "whisper": {whisper}
            }},
            "item": {{
                "name": "Dusk Ward",
                "typeLine": "Vaal Regalia",
                "baseType": "Vaal Regalia",
                "rarity": "Rare",
                "ilvl": 84,
                "identified": true,
                "properties": [
                    {{"name": "Quality", "values": [["+18%", 1]], "displayMode": 0}},
                    {{"name": "Energy Shield", "values": [["453", 1]], "displayMode": 0}}
                ],
                "requirements": [
                    {{"name": "Level", "values": [["68", 0]], "displayMode": 0}},
                    {{"name": "Int", "values": [["194", 0]], "displayMode": 1}}
                ],
                "sockets": [
                    {{"group": 0, "attr": "I", "sColour": "B"}},
                    {{"group": 0, "attr": "I", "sColour": "B"}}
                ],
                "explicitMods": [
                    "39% increased Energy Shield",
                    "+29 to maximum Energy Shield",
                    "+20 to maximum Life",
                    "+12% to all Elemental Resistances"
                ],
                "corrupted": true
            }}
        }}"#,
    )
}
