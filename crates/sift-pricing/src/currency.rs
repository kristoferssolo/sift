//! Currencies, exchange rates and prices
use std::{borrow::Borrow, collections::HashMap, fmt};

use crate::is_valid;

/// `PoE1`'s everyday currency and the base of poe.ninja's `PoE1` prices
pub const CHAOS_ORB: &str = "Chaos Orb";
/// The high-value currency of both games and the base of poe.ninja's `PoE2`
/// prices
pub const DIVINE_ORB: &str = "Divine Orb";
/// `PoE2`'s everyday currency
pub const EXALTED_ORB: &str = "Exalted Orb";

/// A currency by its English item name, such as `Chaos Orb`
///
/// Names are the key every source shares: poe.ninja reports names, and the
/// Currency Exchange's base item ids map to them through the game data
#[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub struct CurrencyName(String);

impl CurrencyName {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CurrencyName {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl Borrow<str> for CurrencyName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CurrencyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An amount of one currency
#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    pub amount: f64,
    pub currency: CurrencyName,
}

impl Price {
    #[must_use]
    pub fn new(amount: f64, currency: impl Into<CurrencyName>) -> Self {
        Self {
            amount,
            currency: currency.into(),
        }
    }
}

/// The value of each known currency in one base currency
///
/// The base is always present with value 1. Every other value is finite and
/// positive, so conversions never divide by zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Rates {
    base: CurrencyName,
    values: HashMap<CurrencyName, f64>,
}

impl Rates {
    #[must_use]
    pub fn new(base: impl Into<CurrencyName>) -> Self {
        let base = base.into();
        let values = HashMap::from([(base.clone(), 1.0)]);
        Self { base, values }
    }

    /// Record that one `currency` is worth `value` base units
    ///
    /// Returns false, changing nothing, for the base itself and for a value
    /// that is not finite and positive.
    pub fn insert(&mut self, currency: impl Into<CurrencyName>, value: f64) -> bool {
        let currency = currency.into();
        if currency == self.base || !is_valid(value) {
            return false;
        }
        self.values.insert(currency, value);
        true
    }

    #[must_use]
    pub const fn base(&self) -> &CurrencyName {
        &self.base
    }

    /// Base units one `currency` is worth
    #[must_use]
    pub fn value(&self, currency: &str) -> Option<f64> {
        self.values.get(currency).copied()
    }

    /// Units of `to` one `from` is worth
    #[must_use]
    pub fn rate(&self, from: &str, to: &str) -> Option<f64> {
        Some(self.value(from)? / self.value(to)?)
    }

    /// `price` expressed in `to`
    #[must_use]
    pub fn convert(&self, price: &Price, to: &str) -> Option<Price> {
        let amount = price.amount * self.rate(price.currency.as_str(), to)?;
        Some(Price::new(amount, to))
    }

    /// The same rates with `base` as the base currency
    #[must_use]
    pub fn rebase(&self, base: &str) -> Option<Self> {
        let scale = self.value(base)?;
        let mut rebased = Self::new(base);
        for (currency, value) in &self.values {
            rebased.insert(currency.clone(), value / scale);
        }
        Some(rebased)
    }

    /// Add the currencies only `other` knows, converted through a currency
    /// both know
    ///
    /// Values already here win. The bridge is this base, else the other
    /// base, else the first shared currency by name. Without a shared
    /// currency nothing changes.
    pub fn fill_from(&mut self, other: &Self) {
        let scale_through = |shared: &str| Some(self.value(shared)? / other.value(shared)?);
        let mut shared: Vec<&CurrencyName> = self
            .values
            .keys()
            .filter(|name| other.values.contains_key(*name))
            .collect();
        shared.sort_unstable();
        let Some(scale) = [&self.base, &other.base]
            .into_iter()
            .chain(shared)
            .find_map(|name| scale_through(name.as_str()))
        else {
            return;
        };
        for (currency, value) in &other.values {
            if !self.values.contains_key(currency) {
                self.insert(currency.clone(), value * scale);
            }
        }
    }

    /// Every currency and its value in the base, in no particular order
    pub fn iter(&self) -> impl Iterator<Item = (&CurrencyName, f64)> {
        self.values
            .iter()
            .map(|(currency, value)| (currency, *value))
    }

    /// Number of currencies, the base included
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the base is the only currency
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.len() <= 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poe1() -> Rates {
        let mut rates = Rates::new(CHAOS_ORB);
        assert!(rates.insert(DIVINE_ORB, 235.0));
        assert!(rates.insert("Orb of Alchemy", 0.0625));
        rates
    }

    #[test]
    fn converts_between_any_two_known_currencies() {
        let rates = poe1();
        let price = Price::new(2.0, DIVINE_ORB);
        assert_eq!(
            rates.convert(&price, CHAOS_ORB),
            Some(Price::new(470.0, CHAOS_ORB))
        );
        assert_eq!(
            rates.convert(&Price::new(32.0, "Orb of Alchemy"), CHAOS_ORB),
            Some(Price::new(2.0, CHAOS_ORB))
        );
        assert_eq!(rates.rate(CHAOS_ORB, CHAOS_ORB), Some(1.0));
        assert_eq!(rates.convert(&price, "Mirror of Kalandra"), None);
    }

    #[test]
    fn invalid_values_and_the_base_are_refused() {
        let mut rates = poe1();
        for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(!rates.insert("Orb of Fusing", value), "{value}");
        }
        assert!(!rates.insert(CHAOS_ORB, 2.0));
        assert_eq!(rates.value(CHAOS_ORB), Some(1.0));
        assert_eq!(rates.len(), 3);
    }

    #[test]
    fn rebasing_keeps_every_rate() {
        let rates = poe1();
        let divine = rates.rebase(DIVINE_ORB).unwrap();
        assert_eq!(divine.base().as_str(), DIVINE_ORB);
        assert_eq!(divine.value(DIVINE_ORB), Some(1.0));
        assert_eq!(divine.value(CHAOS_ORB), Some(1.0 / 235.0));
        assert_eq!(divine.rate(DIVINE_ORB, CHAOS_ORB), Some(235.0));
        assert!(rates.rebase("Mirror of Kalandra").is_none());
    }

    #[test]
    fn filling_converts_through_a_shared_currency() {
        let mut rates = poe1();
        let mut other = Rates::new(DIVINE_ORB);
        other.insert(CHAOS_ORB, 1.0 / 200.0);
        other.insert("Mirror of Kalandra", 1300.0);
        rates.fill_from(&other);
        // Existing values win, the new one is scaled into chaos
        assert_eq!(rates.value(DIVINE_ORB), Some(235.0));
        assert_eq!(rates.value("Mirror of Kalandra"), Some(1300.0 * 200.0));

        let mut lone = Rates::new("Exalted Orb");
        lone.fill_from(&Rates::new("Gold"));
        assert!(lone.is_empty());
    }
}
