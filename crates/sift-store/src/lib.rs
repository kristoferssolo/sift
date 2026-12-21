//! Native Sift directories, settings and asynchronous database handles
mod database;
mod settings;

use etcetera::app_strategy::{AppStrategy, AppStrategyArgs, choose_native_strategy};
use std::{io, path::PathBuf};
use thiserror::Error;

pub use crate::database::{Cache, State};
pub use crate::settings::Settings;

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
    Parse(#[from] toml::de::Error),
    #[error("cannot encode settings")]
    Encode(#[from] toml::ser::Error),
    #[error("invalid or unsupported settings schema")]
    Schema,
    #[error("settings schema {0} is read-only")]
    ReadOnly(i64),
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
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::PoolClosed => Self::Closed,
            other => Self::Database(other),
        }
    }
}
