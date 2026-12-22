//! The synchronous half of a price check: from clipboard text to an item
//! card, before any request

use sift_data::Tables;
use sift_filter::{BaseTypes, Context, Document, Visibility};
use sift_game::Game;
use sift_item::{Item, Language, ParseError};
use sift_stats::StatIndex;
use sift_trade::{BuildError, BuildOptions, TradeQuery};
use thiserror::Error;

/// What the UI shows before prices arrive
#[derive(Clone, Debug, PartialEq)]
pub struct ItemCard {
    pub item: Item,
    /// The search the card starts with; its stat filters are the card's mod
    /// rows
    pub query: TradeQuery,
    /// How the loot filter shows the item; `None` without a filter or when
    /// the filter cannot decide
    pub verdict: Option<Visibility>,
}

/// Why clipboard text produced no card
#[derive(Debug, Error)]
pub enum PrepareError {
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error(transparent)]
    Build(#[from] BuildError),
}

/// One game's matcher data and loot filter
#[derive(Debug)]
pub struct GameData {
    game: Game,
    stats: StatIndex,
    bases: BaseTypes,
    filter: Option<Document>,
}

impl GameData {
    /// Data built from decoded `tables` of `game`, without a loot filter
    #[must_use]
    pub fn new(game: Game, tables: Tables) -> Self {
        let bases = BaseTypes::new(&tables);
        Self {
            game,
            stats: StatIndex::new(game, tables),
            bases,
            filter: None,
        }
    }

    /// Data from the embedded English baseline of `game`
    ///
    /// # Errors
    ///
    /// Returns the bundle validation error of an inconsistent baseline.
    pub fn baseline(game: Game) -> Result<Self, sift_data::Error> {
        sift_data::baseline(game).map(|tables| Self::new(game, tables))
    }

    /// Use `filter` for verdicts; a filter for the other game is ignored
    #[must_use]
    pub fn with_filter(mut self, filter: Document) -> Self {
        self.filter = (filter.game() == self.game).then_some(filter);
        self
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    /// Parse `text`, match its stats, build the search and ask the filter
    ///
    /// # Errors
    ///
    /// Returns [`PrepareError`] when the text is not an item of this game.
    pub fn prepare(&self, text: &str) -> Result<ItemCard, PrepareError> {
        // The capture flow does not detect the client language yet
        let item = sift_item::parse(text, self.game, Language::English)?;
        let stats = self.stats.match_item(&item);
        let query = TradeQuery::build(self.game, &item, &stats, &BuildOptions::default())?;
        let verdict = self.filter.as_ref().and_then(|filter| {
            let context = Context::new(self.game).with_base_types(&self.bases);
            filter
                .verdict(&item, &context)
                .ok()
                .and_then(|verdict| verdict.visibility())
        });
        Ok(ItemCard {
            item,
            query,
            verdict,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = "Item Class: Rings\nRarity: Rare\nRapture Loop\nTwo-Stone Ring\n--------\nItem Level: 84\n--------\n+42 to maximum Life\n+38% to Lightning Resistance\n";

    fn poe1() -> GameData {
        GameData::baseline(Game::Poe1).expect("embedded baseline")
    }

    #[test]
    fn a_card_carries_the_item_and_its_query() {
        let card = poe1().prepare(RING).expect("a ring");
        assert_eq!(card.item.name(), "Rapture Loop");
        assert_eq!(card.query.stats.len(), 2);
        assert!(card.query.stats.iter().all(|stat| stat.enabled));
        assert_eq!(card.verdict, None);
    }

    #[test]
    fn the_filter_decides_the_verdict() {
        let filter = Document::parse("Hide\n  Rarity Rare\n", Game::Poe1);
        let card = poe1().with_filter(filter).prepare(RING).expect("a ring");
        assert_eq!(card.verdict, Some(Visibility::Hide));

        let filter = Document::parse("Hide\n  Rarity Unique\n", Game::Poe1);
        let card = poe1().with_filter(filter).prepare(RING).expect("a ring");
        assert_eq!(card.verdict, Some(Visibility::Show), "unmatched shows");
    }

    #[test]
    fn a_filter_for_the_other_game_is_ignored() {
        let filter = Document::parse("Hide\n", Game::Poe2);
        let card = poe1().with_filter(filter).prepare(RING).expect("a ring");
        assert_eq!(card.verdict, None);
    }

    #[test]
    fn text_that_is_no_item_gives_no_card() {
        assert!(matches!(
            poe1().prepare("hello"),
            Err(PrepareError::Parse(_))
        ));
    }
}
