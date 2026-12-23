//! Past price checks for the demo's history tab

use color_eyre::eyre::Result;
use sift_core::{history::LIMIT, price_check::GameData};
use sift_game::Game;
use sift_store::{CheckRecord, PriceRecord, State};

use crate::NOW;

/// An item checked `minutes` ago
struct Past {
    text: &'static str,
    minutes: i64,
    price: Price,
}

enum Price {
    /// The cheapest listing, in a trade currency
    Listed(f64, &'static str),
    /// A poe.ninja estimate, in a named currency
    Estimated(f64, &'static str),
    /// The search found nothing or failed
    None,
}

/// The past checks of a game, newest first
macro_rules! past {
    ($($path:literal, $minutes:literal, $price:expr;)+) => {
        &[$(Past { text: fixture!("sift-item", $path), minutes: $minutes, price: $price }),+]
    };
}

const POE1: &[Past] = past![
    "poe1/unique-jewel-advanced.txt", 2, Price::Listed(3.2, "divine");
    "poe1/influenced-fractured-boots-advanced.txt", 6, Price::Listed(85.0, "chaos");
    "poe1/divination-card.txt", 11, Price::Estimated(9.4, "Divine Orb");
    "poe1/mirrored-unique-amulet.txt", 28, Price::Estimated(12.0, "Chaos Orb");
    "poe1/unidentified-rare-helmet.txt", 41, Price::None;
    "poe1/cluster-jewel-basic.txt", 64, Price::Listed(48.0, "chaos");
    "poe1/vaal-skill-gem.txt", 130, Price::Estimated(19.0, "Chaos Orb");
    "poe1/rare-map-corrupted.txt", 1100, Price::Listed(4.0, "chaos");
    "poe1/normal-superior-base.txt", 1150, Price::Listed(2.0, "chaos");
    "poe1/logbook-unknown-sections.txt", 1290, Price::Listed(26.0, "chaos");
    "poe1/synthesised-ring-basic.txt", 4400, Price::Listed(140.0, "chaos");
];

const POE2: &[Past] = past![
    "poe2/ee2-high-damage-rare-item.txt", 2, Price::Listed(3.0, "divine");
    "poe2/ee2-mageblood.txt", 6, Price::Estimated(21.5, "Divine Orb");
    "poe2/sanctified-mirrored-amulet.txt", 11, Price::Listed(85.0, "exalted");
    "poe2/rare-ring-basic.txt", 28, Price::None;
    "poe2/ee2-heart-of-the-well.txt", 41, Price::Estimated(1.8, "Divine Orb");
    "poe2/ee2-two-implicit-item.txt", 64, Price::Listed(26.0, "exalted");
    "poe2/ee2-spectre-inc-spirit.txt", 130, Price::Listed(12.0, "exalted");
    "poe2/ee2-rare-map.txt", 1100, Price::Listed(4.0, "exalted");
    "poe2/ee2-wand-rare-item.txt", 1150, Price::Listed(48.0, "exalted");
    "poe2/ee2-unique-item.txt", 1290, Price::Estimated(19.0, "Exalted Orb");
    "poe2/ee2-bow-three-augments.txt", 4400, Price::Listed(2.0, "divine");
];

const fn past(game: Game) -> &'static [Past] {
    match game {
        Game::Poe1 => POE1,
        Game::Poe2 => POE2,
    }
}

/// The items to check one after the other
pub fn items(game: Game) -> impl Iterator<Item = &'static str> {
    past(game).iter().map(|past| past.text).cycle()
}

/// Record the past checks of the game that `data` is for
///
/// # Errors
///
/// Fails when a fixture no longer parses or the store cannot be written.
pub async fn seed(store: &State, game: Game, data: &GameData) -> Result<()> {
    let name = match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    };
    for past in past(game).iter().rev() {
        let item = data.prepare(past.text)?.item;
        let (amount, currency, estimated) = match past.price {
            Price::Listed(amount, currency) => (amount, currency, false),
            Price::Estimated(amount, currency) => (amount, currency, true),
            Price::None => (0.0, "", false),
        };
        let price = (!currency.is_empty()).then(|| PriceRecord {
            amount,
            currency: currency.to_owned(),
            estimated,
        });
        let ago = past.minutes.saturating_mul(60);
        let record = CheckRecord {
            game: name.to_owned(),
            league: "Standard".to_owned(),
            at: NOW.cast_signed().saturating_sub(ago),
            name: item.name().to_owned(),
            base: item.base().or_else(|| item.class()).map(str::to_owned),
            price,
            item: past.text.to_owned(),
        };
        store.history().add(&record, LIMIT).await?;
    }
    Ok(())
}
