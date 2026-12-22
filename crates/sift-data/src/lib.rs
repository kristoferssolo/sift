//! English game data. Each compressed frame contains a postcard header followed
//! by the tables for that schema. Row order is part of the wire format.
//! Each baseline lives in a separate file. Replace only `baseline` to feed
//! downloaded bytes through the same validator in a future release.
use serde::{Deserialize, Serialize};
use sift_game::Game;
use thiserror::Error;

const SCHEMA: u16 = 2;
const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text(pub u32);

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub name: String,
    pub revision: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Base {
    pub id: Text,
    pub name: Text,
    /// Row in the classes table.
    pub class: u32,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trade {
    pub id: Text,
    pub text: Text,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub min: Option<i64>,
    pub max: Option<i64>,
    #[serde(default)]
    pub negated: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roll {
    pub id: Text,
    pub condition: Condition,
    pub format: Text,
    pub handlers: Vec<Text>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description {
    pub stats: Vec<Roll>,
    pub template: Text,
    pub trades: Vec<Trade>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifier {
    pub id: Text,
    pub name: Option<Text>,
    pub generation_type: Text,
    pub level: u32,
    pub stats: Vec<Text>,
}

/// Text one modifier shows on an item, with every number written as `#`
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolLine {
    /// Wordings the roll picks from; more than one only when the roll range
    /// crosses a plural
    pub texts: Vec<Text>,
    /// Game stat id behind the line, with a leading `-` for the wording of
    /// negative rolls. `None` for reward lines, which items sum into their
    /// properties instead of showing
    pub stat: Option<Text>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolMod {
    /// Row in the modifiers table.
    pub modifier: u32,
    pub lines: Vec<PoolLine>,
}

/// Modifiers that can roll on one kind of searchable item
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pool {
    pub name: Text,
    /// Rows in the classes table.
    pub classes: Vec<u32>,
    pub mods: Vec<PoolMod>,
}

/// What the in-game item search accepts and what it can find
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    /// Longest search string in characters
    pub limit: u16,
    pub pools: Vec<Pool>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tables {
    pub patch: String,
    pub sources: Vec<Source>,
    pub strings: Vec<String>,
    pub classes: Vec<Text>,
    pub bases: Vec<Base>,
    pub descriptions: Vec<Description>,
    pub modifiers: Vec<Modifier>,
    pub search: Search,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid or oversized zstd frame")]
    Frame(#[from] std::io::Error),
    #[error("invalid postcard payload")]
    Codec(#[from] postcard::Error),
    #[error("unsupported bundle schema {0}")]
    Schema(u16),
    #[error("unexpected game tag {0}")]
    Game(u8),
    #[error("missing patch or source revision")]
    Metadata,
    #[error("empty or incomplete game data")]
    Incomplete,
    #[error("invalid string or class reference")]
    Reference,
    #[error("trailing bundle bytes")]
    Trailing,
    #[error("bundle exceeds decoded size limit")]
    TooLarge,
}

const fn tag(game: Game) -> u8 {
    match game {
        Game::Poe1 => 1,
        Game::Poe2 => 2,
    }
}

impl Tables {
    #[must_use]
    pub fn text(&self, id: Text) -> Option<&str> {
        self.strings
            .get(usize::try_from(id.0).ok()?)
            .map(String::as_str)
    }

    fn validate(&self) -> Result<(), Error> {
        if self.patch.trim().is_empty()
            || self.sources.is_empty()
            || self
                .sources
                .iter()
                .any(|s| s.name.trim().is_empty() || s.revision.trim().is_empty())
        {
            return Err(Error::Metadata);
        }
        if self.bases.is_empty()
            || self.modifiers.is_empty()
            || !self.descriptions.iter().any(|d| !d.trades.is_empty())
            || self.descriptions.iter().any(|d| d.stats.is_empty())
            || self.search.limit == 0
            || self.search.pools.is_empty()
            || self.search.pools.iter().any(|p| p.mods.is_empty())
        {
            return Err(Error::Incomplete);
        }
        let invalid = |id: &Text| self.text(*id).is_none_or(|s| s.trim().is_empty());
        if self.classes.iter().any(invalid)
            || self.bases.iter().any(|b| {
                invalid(&b.name)
                    || invalid(&b.id)
                    || usize::try_from(b.class)
                        .ok()
                        .and_then(|i| self.classes.get(i))
                        .is_none()
            })
            || self.descriptions.iter().any(|d| {
                invalid(&d.template)
                    || d.stats.iter().any(|r| {
                        invalid(&r.id) || invalid(&r.format) || r.handlers.iter().any(invalid)
                    })
                    || d.trades.iter().any(|t| invalid(&t.id) || invalid(&t.text))
            })
            || self.modifiers.iter().any(|m| {
                invalid(&m.id)
                    || invalid(&m.generation_type)
                    || m.name.iter().chain(&m.stats).any(invalid)
            })
            || self.search.pools.iter().any(|p| !self.valid_pool(p))
        {
            return Err(Error::Reference);
        }
        Ok(())
    }

    fn valid_pool(&self, pool: &Pool) -> bool {
        let valid = |id: &Text| self.text(*id).is_some_and(|s| !s.trim().is_empty());
        valid(&pool.name)
            && pool
                .classes
                .iter()
                .all(|row| usize::try_from(*row).is_ok_and(|i| i < self.classes.len()))
            && pool.mods.iter().all(|m| {
                usize::try_from(m.modifier).is_ok_and(|i| i < self.modifiers.len())
                    && m.lines.iter().all(|line| {
                        !line.texts.is_empty() && line.texts.iter().chain(&line.stat).all(valid)
                    })
            })
    }

    /// Encode preordered tables for one game.
    ///
    /// # Errors
    /// Returns a validation, serialization or compression error.
    pub fn encode(&self, game: Game) -> Result<Vec<u8>, Error> {
        self.validate()?;
        let bytes = postcard::to_stdvec(&(SCHEMA, tag(game), self))?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(zstd::bulk::compress(&bytes, 12)?)
    }

    /// Decode exactly one frame for the requested game.
    ///
    /// # Errors
    /// Rejects malformed, oversized, incompatible or inconsistent bundles.
    pub fn load(game: Game, bytes: &[u8]) -> Result<Self, Error> {
        if zstd::zstd_safe::find_frame_compressed_size(bytes).is_ok_and(|n| n != bytes.len()) {
            return Err(Error::Trailing);
        }
        let raw = zstd::bulk::decompress(bytes, MAX_BYTES)?;
        let ((schema, id), body) = postcard::take_from_bytes::<(u16, u8)>(&raw)?;
        if schema != SCHEMA {
            return Err(Error::Schema(schema));
        }
        if id != tag(game) {
            return Err(Error::Game(id));
        }
        let (tables, rest) = postcard::take_from_bytes::<Self>(body)?;
        if !rest.is_empty() {
            return Err(Error::Trailing);
        }
        tables.validate()?;
        Ok(tables)
    }
}

#[cfg(test)]
mod tests;

/// Load the embedded English baseline.
///
/// # Errors
/// Returns a bundle validation error if the embedded data is inconsistent.
pub fn baseline(game: Game) -> Result<Tables, Error> {
    let bytes: &[u8] = match game {
        Game::Poe1 => include_bytes!("../bundles/poe1.zst"),
        Game::Poe2 => include_bytes!("../bundles/poe2.zst"),
    };
    Tables::load(game, bytes)
}
