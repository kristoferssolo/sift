//! Native Sift directories, settings, loot filter files, recent price checks
//! and asynchronous database handles
mod database;
mod filter;
mod filter_folder;
mod history;
mod settings;

use etcetera::app_strategy::{AppStrategy, AppStrategyArgs, choose_native_strategy};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use thiserror::Error;

pub use crate::database::{Cache, State};
pub use crate::filter::{CHECKPOINT_LIMIT, Checkpoint, FilterChange, FilterFile};
pub use crate::filter_folder::{filter_folders, list_filters};
pub use crate::history::{CheckRecord, CheckSummary, History, PriceRecord};
pub use crate::settings::{
    Currency, GameSettings, HotkeyAction, HotkeyRefused, Hotkeys, InvalidSettings, NameRefused,
    OverlaySize, PROFILE_NAME_LIMIT, Position, Profile, Sellers, Settings,
};

#[derive(Debug)]
pub struct AppDirs {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub logs: PathBuf,
}

impl AppDirs {
    /// Resolve paths without creating them. Returns None without a home directory
    #[must_use]
    pub fn discover() -> Option<Self> {
        let dirs = choose_native_strategy(AppStrategyArgs {
            top_level_domain: "xyz".into(),
            author: "kristofers".into(),
            app_name: "Sift".into(),
        })
        .ok()?;
        Some(Self {
            config: dirs.config_dir(),
            data: dirs.data_dir(),
            cache: dirs.cache_dir(),
            logs: dirs
                .state_dir()
                .unwrap_or_else(|| dirs.data_dir())
                .join("logs"),
        })
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("invalid settings")]
    Invalid(#[from] InvalidSettings),
    #[error("cannot encode settings")]
    Encode(#[from] toml::ser::Error),
    #[error("invalid or unsupported settings schema")]
    Schema,
    #[error("settings schema {0} is from a newer Sift")]
    NewerSettings(i64),
    #[error("database pool closed")]
    Closed,
    #[error("database operation failed")]
    Database(#[source] sqlx::Error),
    #[error("state backup failed")]
    Backup(#[source] sqlx::Error),
    #[error("database migration failed")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("invalid state value")]
    Value(#[from] serde_json::Error),
    #[error("timestamp outside supported range")]
    Timestamp,
    #[error("database integrity check failed: {0}")]
    Integrity(String),
    #[error("corrupt state moved to {path}")]
    Quarantined {
        path: PathBuf,
        #[source]
        source: Box<Self>,
    },
    #[error("the filter file changed on disk since it was loaded")]
    FilterConflict(FilterChange),
    #[error("the filter file is write protected")]
    FilterReadOnly,
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::PoolClosed => Self::Closed,
            other => Self::Database(other),
        }
    }
}

/// Write and flush a temporary file that a rename can put in place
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
