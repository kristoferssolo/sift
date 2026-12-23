//! The dense `PoE1` overview: every category of one league, priced in chaos
use serde::Deserialize;
use sift_game::{Game, LeagueId};

use crate::{
    book::{PriceBook, PriceLine},
    currency::{CHAOS_ORB, Rates},
    error::ParseError,
    ninja::typical,
};

/// The category whose lines are currencies
const CURRENCY: &str = "Currency";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dense {
    #[serde(default)]
    currency_overviews: Vec<Overview>,
    #[serde(default)]
    item_overviews: Vec<Overview>,
}

#[derive(Deserialize)]
struct Overview {
    #[serde(rename = "type")]
    category: String,
    #[serde(default)]
    lines: Vec<Line>,
}

#[derive(Deserialize)]
struct Line {
    name: String,
    #[serde(default)]
    variant: Option<String>,
    chaos: f64,
    /// Daily price change in percent over the last week, oldest first;
    /// days without data are null
    #[serde(default)]
    graph: Vec<Option<f64>>,
}

pub(super) fn parse(league: LeagueId, body: &[u8]) -> Result<PriceBook, ParseError> {
    let dense: Dense = serde_json::from_slice(body)?;
    let overviews = || dense.currency_overviews.iter().chain(&dense.item_overviews);

    let mut rates = Rates::new(CHAOS_ORB);
    for line in overviews()
        .filter(|overview| overview.category == CURRENCY)
        .flat_map(|overview| &overview.lines)
        .filter(|line| line.variant.is_none())
    {
        rates.insert(line.name.as_str(), line.chaos);
    }

    let mut book = PriceBook::new(Game::Poe1, league, rates);
    for overview in overviews() {
        for line in &overview.lines {
            book.push(PriceLine {
                category: overview.category.clone(),
                name: line.name.clone(),
                variant: line.variant.clone(),
                value: line.chaos,
                change: line.graph.iter().rev().find_map(|change| *change),
                volume: None,
                typical: typical(line.chaos, &line.graph),
            });
        }
    }
    Ok(book)
}
