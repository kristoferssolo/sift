//! A `PoE2` exchange overview: one category of one league, priced in the
//! overview's primary currency
use std::collections::HashMap;

use serde::Deserialize;
use sift_game::{Game, LeagueId};

use crate::{
    book::{PriceBook, PriceLine},
    currency::Rates,
    error::ParseError,
    ninja::{ExchangeCategory, typical},
};

#[derive(Deserialize)]
struct Overview {
    core: Core,
    #[serde(default)]
    lines: Vec<Line>,
    #[serde(default)]
    items: Vec<Item>,
}

/// The currencies every overview is priced in
#[derive(Deserialize)]
struct Core {
    #[serde(default)]
    items: Vec<Item>,
    /// Units of each currency one primary currency buys
    #[serde(default)]
    rates: HashMap<String, f64>,
    primary: String,
}

#[derive(Deserialize)]
struct Item {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    id: String,
    primary_value: f64,
    #[serde(default)]
    volume_primary_value: Option<f64>,
    #[serde(default)]
    sparkline: Option<Sparkline>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sparkline {
    #[serde(default)]
    total_change: Option<f64>,
    /// Daily price change in percent over the last week, oldest first;
    /// days without data are null
    #[serde(default)]
    data: Vec<Option<f64>>,
}

pub(super) fn parse(
    league: LeagueId,
    category: ExchangeCategory,
    body: &[u8],
) -> Result<PriceBook, ParseError> {
    let overview: Overview = serde_json::from_slice(body)?;
    let names: HashMap<&str, &str> = overview
        .core
        .items
        .iter()
        .chain(&overview.items)
        .map(|item| (item.id.as_str(), item.name.as_str()))
        .collect();
    let primary = *names
        .get(overview.core.primary.as_str())
        .ok_or_else(|| ParseError::UnknownPrimary(overview.core.primary.clone()))?;

    let mut rates = Rates::new(primary);
    for (id, per_primary) in &overview.core.rates {
        if let Some(name) = names.get(id.as_str()) {
            rates.insert(*name, per_primary.recip());
        }
    }
    if category == ExchangeCategory::Currency {
        for line in &overview.lines {
            if let Some(name) = names.get(line.id.as_str()) {
                rates.insert(*name, line.primary_value);
            }
        }
    }

    let mut book = PriceBook::new(Game::Poe2, league, rates);
    for line in &overview.lines {
        // A line without a described item cannot be named, so it is skipped
        let Some(name) = names.get(line.id.as_str()) else {
            continue;
        };
        book.push(PriceLine {
            category: category.as_str().to_owned(),
            name: (*name).to_owned(),
            variant: None,
            value: line.primary_value,
            change: line.sparkline.as_ref().and_then(|s| s.total_change),
            volume: line.volume_primary_value,
            typical: line
                .sparkline
                .as_ref()
                .and_then(|s| typical(line.primary_value, &s.data)),
        });
    }
    Ok(book)
}
