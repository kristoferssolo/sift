use crate::Error;
use serde::{Serialize, de::DeserializeOwned};
use sqlx::{
    Connection, SqliteConnection, SqlitePool,
    migrate::{MigrateError, Migrator},
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::fs;

static STATE: Migrator = sqlx::migrate!("./migrations/state");
static CACHE: Migrator = sqlx::migrate!("./migrations/cache");

// Primary SQLite result codes. Extended codes keep these in their low byte.
const SQLITE_CORRUPT: u32 = 11;
const SQLITE_NOTADB: u32 = 26;

#[derive(Clone, Copy)]
enum Kind {
    State,
    Cache,
}

impl Kind {
    const fn filename(self) -> &'static str {
        match self {
            Self::State => "state.db",
            Self::Cache => "cache.db",
        }
    }

    async fn connect(self, dir: &Path) -> Result<SqlitePool, Error> {
        let options = SqliteConnectOptions::new()
            .filename(dir.join(self.filename()))
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5));
        check(&options).await?;
        let options = match self {
            Self::State => options.journal_mode(SqliteJournalMode::Wal),
            // No WAL, so deleting cache.db never leaves a stale log to replay.
            Self::Cache => options.journal_mode(SqliteJournalMode::Delete),
        };
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await?;
        if let Err(error) = self.initialize(&pool, dir).await {
            pool.close().await;
            return Err(error);
        }
        Ok(pool)
    }

    async fn initialize(self, pool: &SqlitePool, dir: &Path) -> Result<(), Error> {
        let migrations = match self {
            Self::State => {
                snapshot(pool, dir).await?;
                &STATE
            }
            Self::Cache => &CACHE,
        };
        migrations.run(pool).await?;
        Ok(())
    }

    async fn open(self, dir: &Path) -> Result<SqlitePool, Error> {
        fs::create_dir_all(dir).await?;
        let source = match self.connect(dir).await {
            Err(error) if corrupt(&error) => error,
            result => return result,
        };
        let backup = match self {
            Self::State => {
                let stamp = elapsed()?.as_nanos();
                let dest = dir.join(format!("state.db.corrupt-{stamp}"));
                fs::create_dir(&dest).await?;
                Some(dest)
            }
            Self::Cache => None,
        };
        // Move sidecars first so a failure cannot leave a new DB beside an old WAL.
        for suffix in ["-wal", "-shm", "-journal", ""] {
            let name = format!("{}{suffix}", self.filename());
            let from = dir.join(&name);
            let result = match &backup {
                Some(dest) => fs::rename(from, dest.join(name)).await,
                None => fs::remove_file(from).await,
            };
            match result {
                Err(e) if !suffix.is_empty() && e.kind() == std::io::ErrorKind::NotFound => (),
                other => other?,
            }
        }
        if let Some(dest) = backup {
            return Err(Error::Quarantined {
                path: dest.join(self.filename()),
                source: Box::new(source),
            });
        }
        self.connect(dir).await
    }
}

/// Check integrity on one connection whose PRAGMAs do not read the file, so
/// corruption surfaces here. Its handle is closed before recovery moves the
/// file, which Windows requires; a dropped connection closes asynchronously.
async fn check(options: &SqliteConnectOptions) -> Result<(), Error> {
    let mut conn = SqliteConnection::connect_with(options).await?;
    let result = sqlx::query_scalar::<_, String>("PRAGMA quick_check(1)")
        .fetch_one(&mut conn)
        .await;
    let closed = conn.close().await;
    let report = result?;
    closed?;
    match report.as_str() {
        "ok" => Ok(()),
        _ => Err(Error::Integrity(report)),
    }
}

/// Make a finished rename durable. Windows offers no directory handle to flush.
async fn sync_dir(dir: &Path) -> Result<(), Error> {
    if cfg!(unix) {
        fs::File::open(dir).await?.sync_all().await?;
    }
    Ok(())
}

async fn snapshot(pool: &SqlitePool, dir: &Path) -> Result<(), Error> {
    let existing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema
                       WHERE type = 'table' AND name = '_sqlx_migrations')",
    )
    .fetch_one(pool)
    .await?;
    if !existing {
        return Ok(());
    }
    let path = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
    let filename = path.to_str().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "SQLite snapshot path must be UTF-8",
        )
    })?;
    sqlx::query("VACUUM INTO ?")
        .bind(filename)
        .execute(pool)
        .await
        .map_err(Error::Backup)?;
    // VACUUM INTO does not fsync its output. Windows needs write access to flush.
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .await?
        .sync_all()
        .await?;
    path.persist(dir.join("state.db.bak"))
        .map_err(|e| e.error)?;
    sync_dir(dir).await
}

fn corrupt(error: &Error) -> bool {
    let db = match error {
        Error::Integrity(_) => return true,
        Error::Database(e)
        | Error::Migration(MigrateError::Execute(e) | MigrateError::ExecuteMigration(e, _)) => e,
        _ => return false,
    };
    let sqlx::Error::Database(error) = db else {
        return false;
    };
    error
        .code()
        .and_then(|code| code.parse::<u32>().ok())
        .is_some_and(|code| matches!(code & 0xff, SQLITE_CORRUPT | SQLITE_NOTADB))
}

/// Durable JSON values. Clones share a pool.
#[derive(Clone)]
pub struct State(SqlitePool);
impl State {
    pub(crate) const fn pool(&self) -> &SqlitePool {
        &self.0
    }

    /// Close the pool for every clone.
    ///
    /// # Errors
    /// Retains the fallible close API. Pool shutdown currently cannot fail.
    pub async fn close(self) -> Result<(), Error> {
        self.0.close().await;
        Ok(())
    }

    /// Open state.db on the app-owned Tokio runtime. Existing state is backed up
    /// to state.db.bak before migrations.
    ///
    /// # Errors
    /// Reports startup errors, including the recovery path for corrupt state.
    pub async fn open(data: &Path) -> Result<Self, Error> {
        Kind::State.open(data).await.map(Self)
    }

    /// # Errors
    /// Returns encoding or database errors.
    pub async fn put<T: Serialize + Sync>(&self, key: &str, value: &T) -> Result<(), Error> {
        sqlx::query("INSERT OR REPLACE INTO state (key, value) VALUES (?, ?)")
            .bind(key)
            .bind(serde_json::to_vec(value)?)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// # Errors
    /// Returns decoding or database errors. Missing keys return None.
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, Error> {
        let raw: Option<Vec<u8>> = sqlx::query_scalar("SELECT value FROM state WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.0)
            .await?;
        Ok(raw.map(|v| serde_json::from_slice(&v)).transpose()?)
    }

    /// Every value whose key starts with `prefix`, by the rest of its key
    ///
    /// A value that does not decode is an error of its own, so one written by
    /// a newer version hides no other.
    ///
    /// # Errors
    /// Returns database errors.
    pub async fn list<T: DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<Vec<(String, Result<T, Error>)>, Error> {
        let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT substr(key, length(?1) + 1), value FROM state
             WHERE substr(key, 1, length(?1)) = ?1
             ORDER BY key",
        )
        .bind(prefix)
        .fetch_all(&self.0)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(rest, value)| (rest, serde_json::from_slice(&value).map_err(Error::from)))
            .collect())
    }

    /// # Errors
    /// Returns database errors.
    pub async fn remove(&self, key: &str) -> Result<bool, Error> {
        Ok(sqlx::query("DELETE FROM state WHERE key = ?")
            .bind(key)
            .execute(&self.0)
            .await?
            .rows_affected()
            > 0)
    }
}

fn elapsed() -> Result<Duration, Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Timestamp)
}

fn nanos(duration: Duration) -> Result<i64, Error> {
    i64::try_from(duration.as_nanos()).map_err(|_| Error::Timestamp)
}

/// Disposable bytes with absolute expiry across restarts.
#[derive(Clone)]
pub struct Cache(SqlitePool);
impl Cache {
    /// Close the pool for every clone.
    ///
    /// # Errors
    /// Retains the fallible close API. Pool shutdown currently cannot fail.
    pub async fn close(self) -> Result<(), Error> {
        self.0.close().await;
        Ok(())
    }

    /// Open cache.db on the app-owned Tokio runtime, rebuilding it on corruption.
    ///
    /// # Errors
    /// Returns startup or recovery failures.
    pub async fn open(cache: &Path) -> Result<Self, Error> {
        Kind::Cache.open(cache).await.map(Self)
    }

    /// Replace an entry and purge expired data.
    ///
    /// # Errors
    /// Returns clock, expiry overflow or database errors.
    pub async fn put(&self, key: &str, value: Vec<u8>, ttl: Duration) -> Result<(), Error> {
        let now = elapsed()?;
        let expires = nanos(now.checked_add(ttl).ok_or(Error::Timestamp)?)?;
        let mut tx = self.0.begin().await?;
        sqlx::query("DELETE FROM cache WHERE expires <= ?")
            .bind(nanos(now)?)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT OR REPLACE INTO cache (key, value, expires) VALUES (?, ?, ?)")
            .bind(key)
            .bind(value)
            .bind(expires)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Missing and expired entries return None.
    ///
    /// # Errors
    /// Returns clock or database errors.
    pub async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        Ok(
            sqlx::query_scalar("SELECT value FROM cache WHERE key = ? AND expires > ?")
                .bind(key)
                .bind(nanos(elapsed()?)?)
                .fetch_optional(&self.0)
                .await?,
        )
    }
}
