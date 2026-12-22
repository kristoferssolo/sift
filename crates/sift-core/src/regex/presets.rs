//! Presets in the state database: one value per preset, so a change writes
//! nothing but its own preset

use sift_game::Game;
use sift_regex::Preset;
use sift_store::{Error, State};

/// Identifies one change to the presets
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeId(pub u64);

/// How a change to the presets ended
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: ChangeId,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Another preset has the name, and the request did not say to replace it
    Taken,
    /// Nothing changed
    Failed,
}

/// The presets of one game
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presets {
    /// Sorted by name; `None` when they could not be read
    pub saved: Option<Vec<SavedPreset>>,
    /// The newest change
    pub last: Option<Change>,
}

/// A stored preset
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedPreset {
    pub name: String,
    /// `None` for one this version cannot read, such as one saved by a newer
    /// version; it stays stored
    pub preset: Option<Preset>,
}

/// Where the presets of `game` are stored
const fn prefix(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "regex-preset/poe1/",
        Game::Poe2 => "regex-preset/poe2/",
    }
}

fn key(game: Game, name: &str) -> String {
    format!("{}{name}", prefix(game))
}

/// Every preset of `game`
pub(super) async fn load(store: &State, game: Game) -> Result<Vec<SavedPreset>, Error> {
    let mut saved: Vec<SavedPreset> = store
        .list::<Preset>(prefix(game))
        .await?
        .into_iter()
        .map(|(name, preset)| SavedPreset {
            name,
            preset: preset
                .inspect_err(|error| tracing::warn!(%error, "a regex preset is unreadable"))
                .ok(),
        })
        .collect();
    saved.sort_by_cached_key(|preset| preset.name.to_lowercase());
    Ok(saved)
}

/// Store `preset`, over the one with its name only if `overwrite`
pub(super) async fn save(
    store: &State,
    preset: &Preset,
    overwrite: bool,
) -> Result<Outcome, Error> {
    let saved = load(store, preset.game).await?;
    if !overwrite && saved.iter().any(|other| other.name == preset.name) {
        return Ok(Outcome::Taken);
    }
    store.put(&key(preset.game, &preset.name), preset).await?;
    Ok(Outcome::Done)
}

pub(super) async fn delete(store: &State, game: Game, name: &str) -> Result<Outcome, Error> {
    store.remove(&key(game, name)).await?;
    Ok(Outcome::Done)
}
