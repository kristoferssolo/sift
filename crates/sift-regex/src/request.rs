use serde::{Deserialize, Serialize};

use crate::{engine::EntryId, property::Property};

/// Which of the wanted modifiers and phrases an item needs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Any,
    All,
}

/// Free text to look for, taken literally
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phrase {
    pub text: String,
    /// Whether items need the text or must not have it
    pub wanted: bool,
}

/// Smallest accepted value of a property, from 0 (no limit) to 999
///
/// An item without the property counts as zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Threshold {
    pub property: Property,
    pub min: u16,
}

/// What an item must show to match
///
/// Items need the wanted modifiers and phrases as `mode` says, none of the
/// unwanted ones, and every threshold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub mode: Mode,
    pub wanted: Vec<EntryId>,
    pub unwanted: Vec<EntryId>,
    pub phrases: Vec<Phrase>,
    pub thresholds: Vec<Threshold>,
}
