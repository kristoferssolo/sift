//! The loot filter as it is on disk, shared by verdicts and the editor

use std::sync::{Arc, PoisonError, RwLock};

use sift_filter::{BaseTypes, Context, Document, Visibility};
use sift_game::Game;
use sift_item::Item;

/// One game's loot filter as last loaded or saved
///
/// Clones share the filter: the price checker asks one for verdicts, and the
/// filter editor replaces the document in another after a save.
#[derive(Clone, Debug)]
pub struct SavedFilter {
    game: Game,
    bases: Arc<BaseTypes>,
    document: Arc<RwLock<Option<Arc<Document>>>>,
}

impl SavedFilter {
    /// No filter yet; `bases` resolve the base types of `game`'s items
    #[must_use]
    pub fn new(game: Game, bases: BaseTypes) -> Self {
        Self {
            game,
            bases: Arc::new(bases),
            document: Arc::default(),
        }
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    /// The base types of the game's items
    #[must_use]
    pub const fn bases(&self) -> &Arc<BaseTypes> {
        &self.bases
    }

    /// Use `document` for verdicts from now on; one for the other game
    /// counts as no filter
    pub fn replace(&self, document: Option<Arc<Document>>) {
        let document = document.filter(|document| document.game() == self.game);
        *self
            .document
            .write()
            .unwrap_or_else(PoisonError::into_inner) = document;
    }

    /// How the filter shows `item`; `None` without a filter or when the
    /// filter cannot decide
    #[must_use]
    pub fn verdict(&self, item: &Item) -> Option<Visibility> {
        let document = self
            .document
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        document.verdict(item, &self.context()).ok()?.visibility()
    }

    /// What the matcher knows beyond an item
    pub(super) fn context(&self) -> Context<'_> {
        Context::new(self.game).with_base_types(&self.bases)
    }
}
