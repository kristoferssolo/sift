//! Global subscriber assembly: reloadable filter, rolling log files and the ring buffer

use std::{
    env,
    path::{Path, PathBuf},
};

use tracing::Subscriber;
use tracing_appender::{
    non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard},
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::{
    Registry,
    filter::Targets,
    layer::SubscriberExt,
    reload::{self, Handle},
    util::SubscriberInitExt,
};

use crate::{
    Error,
    crash::install_panic_hook,
    ring::{DEFAULT_CAPACITY, RingBuffer, RingLayer},
};

/// Filter used when [`FILTER_ENV`] is unset or invalid
pub const DEFAULT_FILTER: &str = "info";

/// Environment variable holding the initial filter, such as `info,sift_net=debug`
pub const FILTER_ENV: &str = "SIFT_LOG";

/// Log files are named `sift.<date>.log`
pub const LOG_FILE_PREFIX: &str = "sift";
pub const LOG_FILE_SUFFIX: &str = "log";

/// Daily log files kept before the oldest is deleted
pub const MAX_LOG_FILES: usize = 7;

/// Subscriber settings
#[derive(Clone, Debug)]
pub struct Config {
    /// Directory for rolling logs and crash files; `None` keeps logs in memory only
    pub log_dir: Option<PathBuf>,
    /// Filter directives in [`Targets`] syntax
    pub filter: String,
    pub ring_capacity: usize,
    /// Version written into crash files
    pub app_version: &'static str,
}

impl Config {
    /// Defaults with the filter taken from [`FILTER_ENV`] when it is set
    #[must_use]
    pub fn new(log_dir: Option<PathBuf>, app_version: &'static str) -> Self {
        Self {
            log_dir,
            filter: env::var(FILTER_ENV).unwrap_or_else(|_| DEFAULT_FILTER.to_owned()),
            ring_capacity: DEFAULT_CAPACITY,
            app_version,
        }
    }
}

/// Runtime controls for the installed subscriber; keep it alive until exit so the log
/// writer flushes
#[derive(Debug)]
pub struct Diagnostics {
    filter: FilterHandle,
    ring: RingBuffer,
    _writer: Option<WorkerGuard>,
}

impl Diagnostics {
    #[must_use]
    pub const fn filter(&self) -> &FilterHandle {
        &self.filter
    }

    #[must_use]
    pub const fn ring(&self) -> &RingBuffer {
        &self.ring
    }
}

/// Changes the active filter without restarting
#[derive(Clone, Debug)]
pub struct FilterHandle(Handle<Targets, Registry>);

impl FilterHandle {
    /// Replace the filter with new directives
    ///
    /// # Errors
    /// Returns an error for invalid directives or a dropped subscriber; the previous
    /// filter stays active
    pub fn set(&self, directives: &str) -> Result<(), Error> {
        let targets = directives.parse::<Targets>()?;
        self.0.reload(targets)?;
        Ok(())
    }

    /// The active filter directives, or `None` once the subscriber is dropped
    #[must_use]
    pub fn current(&self) -> Option<String> {
        self.0.with_current(ToString::to_string).ok()
    }
}

/// Install the global subscriber, the `log` bridge and, with a log directory, the panic
/// hook. Call once, after any other panic hook (such as `color_eyre`) is installed
///
/// An invalid filter falls back to [`DEFAULT_FILTER`] and an unusable log directory to
/// memory-only logging; both are logged as warnings once the subscriber is live
///
/// # Errors
/// Returns an error when a global subscriber is already set
pub fn install(config: Config) -> Result<Diagnostics, Error> {
    let (subscriber, diagnostics, problems) = build(&config);
    subscriber.try_init()?;
    for problem in &problems {
        let cause = std::error::Error::source(problem).map(ToString::to_string);
        tracing::warn!(target: "sift::diag", cause, "{problem}; continuing degraded");
    }
    if let Some(dir) = config.log_dir {
        install_panic_hook(dir, config.app_version);
    }
    Ok(diagnostics)
}

/// The subscriber without installing it, for tests and scoped use, with the problems
/// that degraded it
#[must_use]
pub fn build(
    config: &Config,
) -> (
    impl Subscriber + Send + Sync + 'static,
    Diagnostics,
    Vec<Error>,
) {
    let mut problems = Vec::new();
    let targets = config.filter.parse::<Targets>().unwrap_or_else(|error| {
        problems.push(error.into());
        default_targets()
    });
    let (filter_layer, handle) = reload::Layer::new(targets);
    let writer = config
        .log_dir
        .as_deref()
        .and_then(|dir| file_writer(dir).map_err(|error| problems.push(error)).ok());
    let (file_layer, guard) = writer.map_or((None, None), |(writer, guard)| {
        let layer = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(writer);
        (Some(layer), Some(guard))
    });
    let ring = RingBuffer::new(config.ring_capacity);
    let subscriber = Registry::default()
        .with(filter_layer)
        .with(file_layer)
        .with(RingLayer::new(ring.clone()));
    let diagnostics = Diagnostics {
        filter: FilterHandle(handle),
        ring,
        _writer: guard,
    };
    (subscriber, diagnostics, problems)
}

fn default_targets() -> Targets {
    DEFAULT_FILTER.parse().unwrap_or_default()
}

/// Daily rolling files behind a lossy channel; the writer thread blocks on the channel,
/// so it costs nothing while no events arrive
fn file_writer(dir: &Path) -> Result<(NonBlocking, WorkerGuard), Error> {
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(MAX_LOG_FILES)
        .build(dir)
        .map_err(|source| Error::LogDir {
            path: dir.to_owned(),
            source,
        })?;
    Ok(NonBlockingBuilder::default()
        .lossy(true)
        .thread_name("sift-log")
        .finish(appender))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tracing::subscriber::with_default;

    use super::*;

    fn config(log_dir: Option<PathBuf>, filter: &str) -> Config {
        Config {
            log_dir,
            filter: filter.to_owned(),
            ring_capacity: 16,
            app_version: "0.0.0-test",
        }
    }

    #[test]
    fn reloaded_filter_changes_what_is_captured() {
        let (subscriber, diagnostics, problems) = build(&config(None, "warn"));
        assert_eq!(problems.len(), 0);
        with_default(subscriber, || {
            tracing::info!("hidden");
            tracing::warn!("shown");
            diagnostics.filter().set("debug").unwrap();
            tracing::debug!("now shown");
            assert_eq!(diagnostics.filter().current().as_deref(), Some("debug"));
        });
        let messages: Vec<_> = diagnostics
            .ring()
            .recent(16)
            .into_iter()
            .map(|record| record.message)
            .collect();
        assert_eq!(messages, ["shown", "now shown"]);
        assert_eq!(diagnostics.filter().current(), None);
    }

    #[test]
    fn invalid_filters_fall_back_or_are_rejected() {
        let (_subscriber, diagnostics, problems) = build(&config(None, "info,=["));
        assert!(matches!(problems.as_slice(), [Error::Filter(_)]));
        assert_eq!(
            diagnostics.filter().current().as_deref(),
            Some(DEFAULT_FILTER)
        );
        assert!(matches!(
            diagnostics.filter().set("info,=["),
            Err(Error::Filter(_))
        ));
    }

    #[test]
    fn events_reach_the_rolling_log_file() {
        let dir = tempfile::tempdir().unwrap();
        let (subscriber, diagnostics, problems) =
            build(&config(Some(dir.path().to_owned()), "info"));
        assert_eq!(problems.len(), 0);
        with_default(subscriber, || {
            tracing::info!(answer = 42, "written to disk");
        });
        // Dropping the guard flushes the writer thread
        drop(diagnostics);
        let contents: String = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();
        assert!(contents.contains("written to disk answer=42"));
    }

    #[test]
    fn unusable_log_directory_degrades_to_memory_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-a-directory");
        fs::write(&file, "").unwrap();
        let (subscriber, diagnostics, problems) = build(&config(Some(file), "info"));
        assert!(matches!(problems.as_slice(), [Error::LogDir { .. }]));
        with_default(subscriber, || tracing::info!("kept in memory"));
        assert_eq!(diagnostics.ring().latest_seq(), 1);
    }
}
