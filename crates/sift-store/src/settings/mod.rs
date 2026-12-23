//! `settings.toml`: typed settings, migrations and atomic saves
//!
//! This crate owns the types because it also owns the file: a migration has
//! to produce them, and unknown keys have to survive next to them. The values
//! inside, such as a [`Chord`](sift_platform_api::Chord) or a
//! [`LeagueChoice`](sift_pricing::LeagueChoice), belong to lower layers.

mod hotkeys;
mod profile;

use crate::{Error, stage, sync_dir};
use serde::{Deserialize, Serialize};
use sift_game::Game;
use std::{
    fmt::{self, Display, Formatter},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use thiserror::Error as ThisError;
use toml::Table;

use crate::settings::profile::GAME_KEYS;
pub use crate::settings::{
    hotkeys::{HotkeyAction, HotkeyRefused, Hotkeys},
    profile::{
        Currency, GameSettings, NameRefused, OverlaySize, PROFILE_NAME_LIMIT, Position, Profile,
        Sellers,
    },
};

const CURRENT: i64 = 4;
const FILE: &str = "settings.toml";
const BACKUP: &str = "settings.toml.bak";

/// Everything the user chose, for both games
///
/// Keys this version does not know stay in place at every level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    schema: i64,
    #[serde(default)]
    poe1: GameSettings,
    #[serde(default)]
    poe2: GameSettings,
    #[serde(flatten)]
    rest: Table,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: CURRENT,
            poe1: GameSettings::default(),
            poe2: GameSettings::default(),
            rest: Table::new(),
        }
    }
}

impl Settings {
    #[must_use]
    pub const fn game(&self, game: Game) -> &GameSettings {
        match game {
            Game::Poe1 => &self.poe1,
            Game::Poe2 => &self.poe2,
        }
    }

    pub const fn game_mut(&mut self, game: Game) -> &mut GameSettings {
        match game {
            Game::Poe1 => &mut self.poe1,
            Game::Poe2 => &mut self.poe2,
        }
    }

    /// Load settings.toml, migrating in memory. Missing files use defaults
    ///
    /// # Errors
    /// Returns [`Error::NewerSettings`] for a file of a newer Sift, and an
    /// error for unreadable files or invalid settings
    pub fn load(config: &Path) -> Result<Self, Error> {
        match fs::read_to_string(config.join(FILE)) {
            Ok(raw) => migrate(&raw),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Save from a single writer, preserving the previous bytes in settings.toml.bak
    ///
    /// Never replaces a file that [`Self::load`] refuses.
    ///
    /// # Errors
    /// Rejects future schemas, invalid settings and filesystem failures
    pub fn save(&self, config: &Path) -> Result<(), Error> {
        let bytes = toml::to_string_pretty(self)?;
        fs::create_dir_all(config)?;
        let path = config.join(FILE);
        let next = stage(config, bytes.as_bytes())?;
        match fs::read_to_string(&path) {
            Ok(old) => {
                migrate(&old)?;
                stage(config, old.as_bytes())?
                    .persist(config.join(BACKUP))
                    .map_err(|e| e.error)?;
                sync_dir(config)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        next.persist(path).map_err(|e| e.error)?;
        // The rename is atomic either way; a file system that cannot flush a
        // directory only delays when it becomes durable
        let _ = sync_dir(config);
        Ok(())
    }

    /// Rename a damaged settings.toml, so that saving starts a new one
    ///
    /// Returns the damaged file's new path, or `None` when there is no file.
    ///
    /// # Errors
    /// Returns filesystem failures, after which the file is where it was
    pub fn set_aside(config: &Path) -> Result<Option<PathBuf>, Error> {
        let free = (1..=u32::MAX)
            .map(|number| config.join(format!("settings.damaged-{number}.toml")))
            .find(|path| !path.exists());
        let Some(aside) = free else {
            return Err(Error::Schema);
        };
        match fs::rename(config.join(FILE), &aside) {
            Ok(()) => Ok(Some(aside)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

/// Read a settings file of any schema up to [`CURRENT`]
///
/// Every step rewrites the file's text for the next one. Reading a parsed
/// [`Table`] as [`Settings`] instead would turn the dates under unknown keys
/// into strings.
fn migrate(raw: &str) -> Result<Settings, Error> {
    // These messages are about the syntax and quote nothing
    let invalid = |error: toml::de::Error| InvalidSettings::new(raw, &error, error.message());
    let mut table: Table = toml::from_str(raw).map_err(invalid)?;
    let schema = table
        .get("schema")
        .and_then(toml::Value::as_integer)
        .ok_or(Error::Schema)?;
    match schema {
        1 => {
            // Split the original shared game preferences into separate sections
            let game = table.remove("game").unwrap_or_else(|| Table::new().into());
            if table.contains_key("poe1") || table.contains_key("poe2") {
                return Err(Error::Schema);
            }
            table.insert("poe1".into(), game.clone());
            table.insert("poe2".into(), game);
        }
        2 => {
            // Move global preferences to the root without overwriting game sections
            let global = match table.remove("global") {
                Some(toml::Value::Table(global)) => global,
                Some(_) => return Err(Error::Schema),
                None => Table::new(),
            };
            for (key, value) in global {
                if table.insert(key, value).is_some() {
                    return Err(Error::Schema);
                }
            }
        }
        3 => {
            // The game sections became typed. Their old keys had no
            // meaning yet and stay where they are
            let typed = |game: &str| {
                let section = table.get(game).and_then(toml::Value::as_table);
                section.is_some_and(|it| GAME_KEYS.iter().any(|key| it.contains_key(*key)))
            };
            if typed("poe1") || typed("poe2") {
                return Err(Error::Schema);
            }
        }
        CURRENT => {
            // The error's own message quotes the value
            let unexpected = |error| InvalidSettings::new(raw, &error, "unexpected value");
            return Ok(toml::from_str(raw).map_err(unexpected)?);
        }
        newer if newer > CURRENT => return Err(Error::NewerSettings(newer)),
        _ => return Err(Error::Schema),
    }
    table.insert("schema".into(), schema.saturating_add(1).into());
    migrate(&toml::to_string(&table)?).map_err(|error| match error {
        // The line is one of the rewritten text, not of the user's file
        Error::Invalid(invalid) => InvalidSettings {
            line: None,
            ..invalid
        }
        .into(),
        error => error,
    })
}

/// What is wrong with a settings file, without quoting it
///
/// The file holds paths that can tell who the user is, and this text goes
/// into logs and diagnostics.
#[derive(Debug, ThisError)]
pub struct InvalidSettings {
    line: Option<usize>,
    message: String,
}

impl InvalidSettings {
    fn new(raw: &str, error: &toml::de::Error, message: &str) -> Self {
        let before = error.span().and_then(|span| raw.get(..span.start));
        Self {
            line: before.map(|text| text.split('\n').count()),
            message: message.to_owned(),
        }
    }
}

impl Display for InvalidSettings {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn game_keys_name_every_typed_key() {
        let mut settings = GameSettings::default();
        settings.position = Some(Position { x: 1, y: 2 });
        settings.create("Mapping").unwrap();
        let table = Table::try_from(&settings).unwrap();
        assert!(table.keys().eq(GAME_KEYS));
    }

    #[test]
    fn interrupted_before_rename_leaves_old_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "schema = 1").unwrap();
        // Block backup replacement after the new settings have been staged.
        fs::create_dir(dir.path().join("settings.toml.bak")).unwrap();
        assert!(Settings::default().save(dir.path()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "schema = 1");
    }
}
