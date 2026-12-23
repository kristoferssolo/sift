//! Item prices of one league from one source
use std::collections::{HashMap, HashSet};

use sift_game::{Game, LeagueId};

use crate::{
    currency::{CurrencyName, Price, Rates},
    is_valid,
};

/// The price of one item, or one variant of it
#[derive(Clone, Debug, PartialEq)]
pub struct PriceLine {
    /// The source's category, such as `UniqueWeapon` or `Essences`
    pub category: String,
    pub name: String,
    /// The source's variant label, such as `Despot Axe, 6L` or `21/23c`
    pub variant: Option<String>,
    /// Value in the book's base currency
    pub value: f64,
    /// Price change over the source's sparkline window, in percent
    pub change: Option<f64>,
    /// Traded volume in the base currency, when the source reports it
    pub volume: Option<f64>,
    /// Median value over the source's sparkline window, in the base
    /// currency; `None` when it covers too few days to tell
    ///
    /// A price someone pushed up or down for a day or two is far from it.
    pub typical: Option<f64>,
}

impl PriceLine {
    /// Units traded, when the source reports the volume
    #[must_use]
    pub fn traded(&self) -> Option<f64> {
        self.volume.map(|volume| volume / self.value)
    }
}

/// Prices of one game and league, all in one base currency
#[derive(Clone, Debug, PartialEq)]
pub struct PriceBook {
    game: Game,
    league: LeagueId,
    rates: Rates,
    lines: Vec<PriceLine>,
    by_name: HashMap<String, Vec<usize>>,
    seen: HashSet<(String, String, Option<String>)>,
}

impl PriceBook {
    #[must_use]
    pub fn new(game: Game, league: LeagueId, rates: Rates) -> Self {
        Self {
            game,
            league,
            rates,
            lines: Vec::new(),
            by_name: HashMap::new(),
            seen: HashSet::new(),
        }
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    #[must_use]
    pub const fn league(&self) -> &LeagueId {
        &self.league
    }

    /// Currency values in the book's base currency
    #[must_use]
    pub const fn rates(&self) -> &Rates {
        &self.rates
    }

    #[must_use]
    pub const fn base(&self) -> &CurrencyName {
        self.rates.base()
    }

    #[must_use]
    pub fn lines(&self) -> &[PriceLine] {
        &self.lines
    }

    /// Add a line
    ///
    /// Returns false, changing nothing, for a value that is not finite and
    /// positive and for a repeated category, name and variant: sources list
    /// some categories twice.
    pub fn push(&mut self, line: PriceLine) -> bool {
        if !is_valid(line.value) {
            return false;
        }
        let key = (
            line.category.clone(),
            line.name.clone(),
            line.variant.clone(),
        );
        if !self.seen.insert(key) {
            return false;
        }
        self.by_name
            .entry(line.name.clone())
            .or_default()
            .push(self.lines.len());
        self.lines.push(line);
        true
    }

    /// Add the lines and the missing currencies of another book of the same
    /// game, league and base
    ///
    /// Returns false, changing nothing, when the books do not match.
    pub fn merge(&mut self, other: Self) -> bool {
        if other.game != self.game || other.league != self.league || other.base() != self.base() {
            return false;
        }
        self.rates.fill_from(&other.rates);
        for line in other.lines {
            self.push(line);
        }
        true
    }

    /// Every line for an item name
    pub fn named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a PriceLine> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter_map(|&index| self.lines.get(index))
    }

    /// Estimate the price of an item
    ///
    /// With a variant, only that exact variant matches. Without one, the line
    /// without a variant wins; otherwise the cheapest variant is the
    /// estimate, because the variant that fits the item is unknown and the
    /// lower bound is the safer guess.
    #[must_use]
    pub fn estimate(&self, name: &str, variant: Option<&str>) -> Option<Price> {
        let exact = self
            .named(name)
            .find(|line| line.variant.as_deref() == variant);
        let line = match variant {
            Some(_) => exact,
            None => exact.or_else(|| self.named(name).min_by(|a, b| a.value.total_cmp(&b.value))),
        }?;
        Some(Price::new(line.value, self.base().clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(category: &str, name: &str, variant: Option<&str>, value: f64) -> PriceLine {
        PriceLine {
            category: category.to_owned(),
            name: name.to_owned(),
            variant: variant.map(str::to_owned),
            value,
            change: None,
            volume: None,
            typical: None,
        }
    }

    fn book() -> PriceBook {
        let mut book = PriceBook::new(
            Game::Poe1,
            LeagueId("Covens".to_owned()),
            Rates::new("Chaos Orb"),
        );
        assert!(book.push(line(
            "UniqueWeapon",
            "Kingmaker",
            Some("Despot Axe, 6L"),
            36660.0
        )));
        assert!(book.push(line(
            "UniqueWeapon",
            "Kingmaker",
            Some("Despot Axe"),
            6345.0
        )));
        assert!(book.push(line("Currency", "Divine Orb", None, 235.0)));
        book
    }

    #[test]
    fn estimates_match_variants_or_fall_back_to_the_cheapest() {
        let book = book();
        assert_eq!(
            book.estimate("Kingmaker", Some("Despot Axe, 6L")),
            Some(Price::new(36660.0, "Chaos Orb"))
        );
        assert_eq!(
            book.estimate("Kingmaker", None),
            Some(Price::new(6345.0, "Chaos Orb"))
        );
        assert_eq!(
            book.estimate("Divine Orb", None),
            Some(Price::new(235.0, "Chaos Orb"))
        );
        assert_eq!(book.estimate("Kingmaker", Some("5L")), None);
        assert_eq!(book.estimate("Headhunter", None), None);
    }

    #[test]
    fn duplicates_and_invalid_values_are_skipped() {
        let mut book = book();
        assert!(!book.push(line("Currency", "Divine Orb", None, 1.0)));
        assert!(!book.push(line("Currency", "Exalted Orb", None, 0.0)));
        assert!(!book.push(line("Currency", "Exalted Orb", None, f64::NAN)));
        assert_eq!(book.lines().len(), 3);
        assert_eq!(book.named("Divine Orb").count(), 1);
    }

    #[test]
    fn merging_requires_the_same_game_league_and_base() {
        let mut book = book();
        let mut other = PriceBook::new(
            Game::Poe1,
            LeagueId("Covens".to_owned()),
            Rates::new("Chaos Orb"),
        );
        other.push(line("Essence", "Essence of Hatred", None, 3.0));
        assert!(book.merge(other.clone()));
        assert_eq!(book.lines().len(), 4);

        let elsewhere = PriceBook::new(
            Game::Poe1,
            LeagueId("Standard".to_owned()),
            Rates::new("Chaos Orb"),
        );
        assert!(!book.merge(elsewhere));
        let other_game = PriceBook::new(
            Game::Poe2,
            LeagueId("Covens".to_owned()),
            Rates::new("Chaos Orb"),
        );
        assert!(!book.merge(other_game));
    }
}
