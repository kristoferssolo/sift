use crate::Error;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use toml::Table;

const CURRENT: i64 = 3;

#[derive(Debug, Serialize, Deserialize)]
pub struct Settings {
    schema: i64,
    #[serde(default)]
    pub poe1: Table,
    #[serde(default)]
    pub poe2: Table,
    #[serde(flatten)]
    pub global: Table,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: CURRENT,
            poe1: Table::new(),
            poe2: Table::new(),
            global: Table::new(),
        }
    }
}

impl Settings {
    #[must_use]
    pub const fn schema(&self) -> i64 {
        self.schema
    }

    /// Load settings.toml, migrating in memory. Missing files use defaults
    ///
    /// # Errors
    /// Returns an error for unreadable files or invalid settings
    pub fn load(config: &Path) -> Result<Self, Error> {
        match fs::read_to_string(config.join("settings.toml")) {
            Ok(raw) => migrate(&raw),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Save from a single writer, preserving the previous bytes in settings.toml.bak
    ///
    /// # Errors
    /// Rejects future schemas, invalid settings and filesystem failures
    pub fn save(&self, config: &Path) -> Result<(), Error> {
        writable(self.schema)?;
        if ["schema", "poe1", "poe2"]
            .iter()
            .any(|key| self.global.contains_key(*key))
        {
            return Err(Error::Schema);
        }
        let bytes = toml::to_string_pretty(self)?;
        fs::create_dir_all(config)?;
        let path = config.join("settings.toml");
        let next = stage(config, bytes.as_bytes())?;
        match fs::read_to_string(&path) {
            Ok(old) => {
                writable(migrate(&old)?.schema)?;
                stage(config, old.as_bytes())?
                    .persist(config.join("settings.toml.bak"))
                    .map_err(|e| e.error)?;
                sync_dir(config)?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        next.persist(path).map_err(|e| e.error)?;
        sync_dir(config)
    }
}

const fn writable(schema: i64) -> Result<(), Error> {
    if schema == CURRENT {
        Ok(())
    } else {
        Err(Error::ReadOnly(schema))
    }
}

fn stage(dir: &Path, bytes: &[u8]) -> Result<NamedTempFile, Error> {
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Make a finished rename durable. Windows offers no directory handle to flush.
fn sync_dir(dir: &Path) -> Result<(), Error> {
    if cfg!(unix) {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn migrate(raw: &str) -> Result<Settings, Error> {
    let mut table: Table = toml::from_str(raw)?;
    loop {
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
                table.insert("schema".into(), 2.into());
            }
            2 => {
                // Move global preferences to the root without overwriting game sections
                if let Some(value) = table.remove("global") {
                    for (key, value) in value.try_into::<Table>()? {
                        if table.insert(key, value).is_some() {
                            return Err(Error::Schema);
                        }
                    }
                }
                table.insert("schema".into(), CURRENT.into());
            }
            3.. => return Ok(table.try_into()?),
            _ => return Err(Error::Schema),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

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
