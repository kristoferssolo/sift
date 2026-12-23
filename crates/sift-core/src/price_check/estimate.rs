//! What an item usually sells for, from the poe.ninja price book
//!
//! Only items the book prices as they are get an estimate: currency, cards
//! and other named items, gems of a listed level and quality, and uniques.
//! Rares and anything the book is ambiguous about get none.

use std::{
    future::{Future, ready},
    sync::Arc,
};

use sift_game::{Game, LeagueId};
use sift_item::{Item, Rarity, Sockets};
use sift_net::HttpTransport;
use sift_pricing::{DIVINE_ORB, Price, PriceBook, PriceLine};
use sift_store::Currency;

use crate::pricing::{Fetched, PricingService, WallClock};

/// A typical price and who to credit for it
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    /// In the base currency of the price data, chaos or exalted orbs
    pub base: Price,
    /// The same in divine orbs, from one divine on
    pub divine: Option<Price>,
    /// Which of them the user prefers
    pub currency: Currency,
    /// The credit the UI shows with the price
    pub credit: &'static str,
}

/// Where estimates come from
///
/// `()` has no prices, so its checks show no estimate.
pub trait PriceBooks: Send + Sync {
    /// The prices of `league`, or `None` when they are not to be had
    fn price_book(
        &self,
        game: Game,
        league: &LeagueId,
    ) -> impl Future<Output = Option<Fetched<PriceBook>>> + Send;
}

impl PriceBooks for () {
    fn price_book(
        &self,
        _: Game,
        _: &LeagueId,
    ) -> impl Future<Output = Option<Fetched<PriceBook>>> + Send {
        ready(None)
    }
}

impl<T: HttpTransport + 'static, W: WallClock> PriceBooks for Arc<PricingService<T, W>> {
    async fn price_book(&self, game: Game, league: &LeagueId) -> Option<Fetched<PriceBook>> {
        PricingService::price_book(self, game, league)
            .await
            .inspect_err(|error| tracing::debug!(%error, "no price estimate"))
            .ok()
    }
}

impl Estimate {
    pub(super) fn of(item: &Item, book: &Fetched<PriceBook>) -> Option<Self> {
        price(item, &book.value).map(|(base, divine)| Self {
            base,
            divine,
            currency: Currency::default(),
            credit: book.source.credit().text,
        })
    }

    /// The price to show, in the preferred currency where it has one
    #[must_use]
    pub const fn price(&self) -> &Price {
        match (self.currency, &self.divine) {
            (Currency::Divine, Some(divine)) => divine,
            (Currency::Divine | Currency::Base, _) => &self.base,
        }
    }
}

/// The price of `item` in the book's base currency, and in divine orbs from
/// one divine on
fn price(item: &Item, book: &PriceBook) -> Option<(Price, Option<Price>)> {
    let line = line(item, book)?;
    let base = book.base();
    if line.name == base.as_str() {
        // One chaos orb is worth one chaos orb
        return None;
    }
    let price = Price::new(line.value, base.clone());
    let divine = book
        .rates()
        .convert(&price, DIVINE_ORB)
        .filter(|divine| divine.amount >= 1.0 && line.name != DIVINE_ORB);
    Some((price, divine))
}

/// The one line of `book` that prices `item`
fn line<'a>(item: &Item, book: &'a PriceBook) -> Option<&'a PriceLine> {
    let variant = match item.rarity() {
        Some(Rarity::Magic | Rarity::Rare) => return None,
        Some(Rarity::Unique) => return unique(item, book),
        Some(Rarity::Gem) => Some(gem_variant(item)?),
        _ => None,
    };
    book.named(item.name()).find(|line| line.variant == variant)
}

/// Uniques list their base as the variant, with five or six links apart, or
/// have no variant
fn unique<'a>(item: &Item, book: &'a PriceBook) -> Option<&'a PriceLine> {
    let base = item.base().filter(|_| !item.is_unidentified())?;
    let links = item.sockets().map_or(0, Sockets::max_links);
    let named = || book.named(item.name());
    if links >= 5 {
        let variant = format!("{base}, {links}L");
        return named().find(|line| line.variant.as_deref() == Some(variant.as_str()));
    }
    named()
        .find(|line| line.variant.as_deref() == Some(base))
        .or_else(|| named().find(|line| line.variant.is_none()))
}

/// Level, quality and corruption as poe.ninja writes them: `20`, `20/20` or
/// `21/23c`
fn gem_variant(item: &Item) -> Option<String> {
    let mut variant = item.gem_level()?.to_string();
    if let Some(quality) = item.quality().filter(|quality| *quality > 0) {
        variant = format!("{variant}/{quality}");
    }
    if item.is_corrupted() {
        variant.push('c');
    }
    Some(variant)
}

#[cfg(test)]
mod tests {
    use sift_item::Language;
    use sift_pricing::{CHAOS_ORB, Rates};

    use super::*;

    const STARFORGE: &str =
        include_str!("../../../sift-item/tests/fixtures/poe1/unique-two-hand-sword-basic.txt");
    const VAAL_GRACE: &str =
        include_str!("../../../sift-item/tests/fixtures/poe1/vaal-skill-gem.txt");
    const RARE: &str =
        include_str!("../../../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt");

    fn book(lines: &[(&str, Option<&str>, f64)]) -> PriceBook {
        let mut rates = Rates::new(CHAOS_ORB);
        rates.insert(DIVINE_ORB, 235.0);
        let mut book = PriceBook::new(Game::Poe1, LeagueId("Standard".to_owned()), rates);
        for (name, variant, value) in lines {
            assert!(book.push(PriceLine {
                category: "Test".to_owned(),
                name: (*name).to_owned(),
                variant: variant.map(str::to_owned),
                value: *value,
                change: None,
                volume: None,
                typical: None,
            }));
        }
        book
    }

    fn priced(text: &str, book: &PriceBook) -> Option<(f64, String)> {
        let item = sift_item::parse(text, Game::Poe1, Language::English).unwrap();
        price(&item, book).map(|(base, divine)| {
            let price = divine.unwrap_or(base);
            (price.amount, price.currency.as_str().to_owned())
        })
    }

    fn currency(name: &str) -> String {
        format!(
            "Item Class: Stackable Currency\nRarity: Currency\n{name}\n--------\nStack Size: 1/10\n"
        )
    }

    #[test]
    fn uniques_price_by_base_and_links() {
        let book = book(&[
            ("Starforge", Some("Infernal Sword, 6L"), 940.0),
            ("Starforge", Some("Infernal Sword"), 47.0),
        ]);
        assert_eq!(priced(STARFORGE, &book), Some((4.0, DIVINE_ORB.to_owned())));
        let unlinked = STARFORGE.replace("R-R-R-R-G-B", "R-R-R-R G-B");
        assert_eq!(priced(&unlinked, &book), Some((47.0, CHAOS_ORB.to_owned())));
    }

    #[test]
    fn a_five_link_never_borrows_another_price() {
        let book = book(&[("Starforge", Some("Infernal Sword"), 47.0)]);
        let linked = STARFORGE.replace("R-R-R-R-G-B", "R-R-R-R-G B");
        assert_eq!(priced(&linked, &book), None);
    }

    #[test]
    fn gems_price_only_at_a_listed_level_and_quality() {
        let listed = book(&[("Vaal Grace", Some("21/23c"), 90.0)]);
        assert_eq!(
            priced(VAAL_GRACE, &listed),
            Some((90.0, CHAOS_ORB.to_owned()))
        );
        let other = book(&[("Vaal Grace", Some("20/20c"), 90.0)]);
        assert_eq!(priced(VAAL_GRACE, &other), None);
    }

    #[test]
    fn currency_prices_by_name_but_not_in_itself() {
        let book = book(&[
            (CHAOS_ORB, None, 1.0),
            (DIVINE_ORB, None, 235.0),
            ("Mirror of Kalandra", None, 470.0),
        ]);
        let chaos = |amount| Some((amount, CHAOS_ORB.to_owned()));
        assert_eq!(priced(&currency(CHAOS_ORB), &book), None);
        assert_eq!(priced(&currency(DIVINE_ORB), &book), chaos(235.0));
        assert_eq!(
            priced(&currency("Mirror of Kalandra"), &book),
            Some((2.0, DIVINE_ORB.to_owned()))
        );
        assert_eq!(priced(&currency("Orb of Chance"), &book), None);
    }

    #[test]
    fn rares_have_no_estimate_even_if_a_name_matches() {
        assert_eq!(priced(RARE, &book(&[("Carrion Shell", None, 5.0)])), None);
    }
}
