//! Search strings for the stash and map windows of Path of Exile 1 and 2
//!
//! An [`Engine`] holds the modifiers one [`Tool`] can search for. It turns a
//! [`Request`] into the shortest search it can find that matches exactly the
//! requested items, or explains how to get below the game's length limit.
//!
//! Exactness holds for the modifiers in the tool's pool, the names of base
//! items and affixes, and the fixed text of the items. Unique items and the
//! random names of rare items are outside it.
//!
//! ```
//! use sift_data::baseline;
//! use sift_game::Game;
//! use sift_regex::{Engine, EntryId, Outcome, Property, Request, Threshold, Tool};
//!
//! let engine = Engine::new(Game::Poe1, Tool::Maps, &baseline(Game::Poe1)?)?;
//! let answer = engine.search(&Request {
//!     unwanted: vec![EntryId::new("map_player_has_level_X_vulnerability")],
//!     thresholds: vec![Threshold { property: Property::AtlasDrops, min: 80 }],
//!     ..Request::default()
//! })?;
//! let Outcome::Fits(search) = answer.outcome else { panic!("{answer:?}") };
//! assert_eq!(search.as_str(), r#"!abil "ops: \+([89]\d|\d{3})""#);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod engine;
mod outcome;
mod preset;
mod property;
mod request;
mod tool;

pub use crate::{
    engine::{Engine, Entry, EntryId},
    outcome::{Answer, Error, Outcome, Reduced, SearchText, TooLong},
    preset::{Preset, PresetError},
    property::Property,
    request::{Mode, Phrase, Request, Threshold},
    tool::Tool,
};
