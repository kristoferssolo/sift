//! The synchronous half of a price check: from clipboard text to an item
//! card, before any request

use std::{fmt, sync::Arc};

use sift_data::Tables;
use sift_filter::{BaseTypes, Document, Visibility};
use sift_game::Game;
use sift_item::{Item, Language, ParseError};
use sift_stats::StatIndex;
use sift_trade::{BuildError, BuildOptions, TradeQuery};
use thiserror::Error;

use crate::filter_editor::SavedFilter;

/// An item as the game copied it
///
/// It can hold a note the player wrote, so its `Debug` output leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemText(Arc<str>);

impl ItemText {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ItemText {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl fmt::Debug for ItemText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemText")
            .field("bytes", &self.0.len())
            .finish_non_exhaustive()
    }
}

/// What the UI shows before prices arrive
///
/// The parsed item also holds the player's note, so the `Debug` output only
/// names the item.
#[derive(Clone, PartialEq)]
pub struct ItemCard {
    pub item: Item,
    /// What `item` was parsed from, which the history keeps
    pub text: ItemText,
    /// The search the card starts with; its stat filters are the card's mod
    /// rows
    pub query: TradeQuery,
    /// How the loot filter shows the item; `None` without a filter or when
    /// the filter cannot decide
    pub verdict: Option<Visibility>,
}

impl fmt::Debug for ItemCard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemCard")
            .field("item", &self.item.name())
            .field("text", &self.text)
            .field("query", &self.query)
            .field("verdict", &self.verdict)
            .finish_non_exhaustive()
    }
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
    filter: SavedFilter,
}

impl GameData {
    /// Data built from decoded `tables` of `game`, without a loot filter
    #[must_use]
    pub fn new(game: Game, tables: Tables) -> Self {
        let bases = BaseTypes::new(&tables);
        Self {
            game,
            stats: StatIndex::new(game, tables),
            filter: SavedFilter::new(game, bases),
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
    pub fn with_filter(self, filter: Document) -> Self {
        self.filter.replace(Some(Arc::new(filter)));
        self
    }

    /// The filter behind the verdicts, to share with the filter editor
    #[must_use]
    pub fn filter(&self) -> SavedFilter {
        self.filter.clone()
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
        let verdict = self.filter.verdict(&item);
        Ok(ItemCard {
            item,
            text: text.into(),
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
