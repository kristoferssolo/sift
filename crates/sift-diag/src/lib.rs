//! Layer 2 diagnostics: the `tracing` subscriber, rolling file logs, an in-memory ring
//! buffer, panic crash files and the redacted `sift diagnose` bundle
//!
//! [`install`] assembles the global subscriber once per process:
//!
//! - a reloadable [`Targets`](tracing_subscriber::filter::Targets) filter, changed at
//!   runtime through [`FilterHandle`]
//! - daily rolling log files written by a dedicated thread that blocks on its channel,
//!   so an idle process takes no wakeups
//! - a bounded [`RingBuffer`] of recent events for the diagnostics view, read without
//!   polling: [`RingBuffer::latest_seq`] is one atomic load
//! - a panic hook that writes a crash file next to the logs
//!
//! [`Bundle`] gathers versions, system details, backend choices, capabilities, settings,
//! recent logs and crash files, all passed through a [`Redactor`] before they are
//! written.
//!
//! Profiler integration (Tracy) is deliberately absent; it belongs behind an optional
//! layer added here when profiling work needs it.

mod bundle;
mod crash;
mod redact;
mod ring;
mod subscriber;
mod system;

use std::{io, path::PathBuf};

use thiserror::Error;

pub use crate::bundle::{
    BUNDLE_SCHEMA, Bundle, BundleSources, CrashFile, LogFile, SettingsSnapshot,
};
pub use crate::crash::{CRASH_FILE_PREFIX, install_panic_hook, render_crash, write_crash};
pub use crate::redact::{REDACTED, Redactor};
pub use crate::ring::{DEFAULT_CAPACITY, MAX_MESSAGE_BYTES, Record, RingBuffer, RingLayer};
pub use crate::subscriber::{
    Config, DEFAULT_FILTER, Diagnostics, FILTER_ENV, FilterHandle, LOG_FILE_PREFIX,
    LOG_FILE_SUFFIX, MAX_LOG_FILES, build, install,
};
pub use crate::system::SystemInfo;

#[derive(Debug, Error)]
pub enum Error {
    #[error("cannot open the log directory {path}")]
    LogDir {
        path: PathBuf,
        #[source]
        source: tracing_appender::rolling::InitError,
    },
    #[error("cannot install the global tracing subscriber")]
    Install(#[from] tracing_subscriber::util::TryInitError),
    #[error("invalid log filter")]
    Filter(#[from] tracing_subscriber::filter::ParseError),
    #[error("cannot reload the log filter")]
    Reload(#[from] tracing_subscriber::reload::Error),
    #[error("cannot encode the diagnostics bundle")]
    Encode(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}
