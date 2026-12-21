use thiserror::Error;

/// Why clipboard text could not be read as an item
#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseError {
    /// The text has no visible lines
    #[error("item text is empty")]
    Empty,
    /// The text is larger than any item the game produces
    #[error("item text is {len} bytes, over the {max} byte limit")]
    TooLong { len: usize, max: usize },
    /// The first section has neither an `Item Class:` nor a `Rarity:` line
    #[error("first section has neither an item class nor a rarity line")]
    NotAnItem,
    /// The name plate ends before the item name
    #[error("name plate has no item name")]
    MissingName,
    /// The name plate has more lines than a name and a base type
    #[error("name plate has {0} name lines, expected one or two")]
    NamePlate(usize),
}
