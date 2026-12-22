use sift_game::Game;
use thiserror::Error;

use crate::{engine::EntryId, property::Property, tool::Tool};

/// Text to paste into the search box
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SearchText(String);

impl SearchText {
    pub(crate) const fn new(text: String) -> Self {
        Self(text)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Length in characters, as the game counts it
    #[must_use]
    pub fn length(&self) -> usize {
        self.0.chars().count()
    }
}

/// Result for one request
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Requested ids the current game data has no entry for; the outcome
    /// ignores them
    pub missing: Vec<EntryId>,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to search for: the request is empty, or none of its wanted
    /// modifiers exist any more
    Empty,
    Fits(SearchText),
    TooLong(TooLong),
}

/// A search over the game's limit, and the ways to get below it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooLong {
    /// The whole search, which the game would cut off
    pub search: SearchText,
    pub limit: usize,
    /// Fewer modifiers in one search; `None` when phrases and thresholds
    /// alone are too long
    pub reduced: Option<Reduced>,
    /// Several searches that together find the same items, each of which
    /// fits. Only a request for any of several modifiers can be split
    pub split: Option<Vec<SearchText>>,
}

/// The search left after dropping modifiers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reduced {
    /// Entries to drop, the longest to search for first
    pub drop: Vec<EntryId>,
    pub search: SearchText,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Error {
    #[error("{tool} searches do not exist in {game}")]
    UnsupportedTool { game: Game, tool: Tool },
    #[error("the game data has no {0} pool")]
    MissingPool(Tool),
    #[error("every item with {0} also has an unwanted modifier")]
    Conflict(EntryId),
    #[error("no text tells {0} apart from other modifiers")]
    Indistinct(EntryId),
    #[error("items of this tool do not show {0:?}")]
    UnsupportedProperty(Property),
    #[error("thresholds go up to 999, not {0}")]
    ThresholdTooHigh(u16),
    #[error("the game cannot search for {0:?}")]
    UnsearchablePhrase(String),
}
