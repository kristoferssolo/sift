//! Typed errors for `sift-perf-harness`

use std::{io, path::PathBuf};

use thiserror::Error;

/// Failure modes returned by the performance measurement harness
#[derive(Debug, Error)]
pub enum HarnessError {
    /// CLI arguments were invalid or incomplete
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),

    /// Target `sift` binary was not found on disk
    #[error("sift binary not found at `{}` (build it first with `cargo build --locked --release -p sift-app --features perf-probe`)", path.display())]
    BinaryNotFound { path: PathBuf },

    /// Failed to spawn or wait on the `sift` process
    #[error("failed to run `{}`: {source}", path.display())]
    ProcessIo {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// `sift` exited unexpectedly before the measurement window finished
    #[error("sift exited prematurely during {phase}: {detail}")]
    PrematureExit { phase: &'static str, detail: String },

    /// `sift` did not complete a probe pass before the timeout elapsed
    #[error("sift timed out during {phase} after {timeout_secs}s")]
    Timeout {
        phase: &'static str,
        timeout_secs: u64,
    },

    /// The `SIFT_PERF` stdout protocol emitted by `sift` was missing or malformed
    #[error("malformed perf probe output during {phase}: {detail}")]
    Protocol { phase: &'static str, detail: String },

    /// OS-level process sampling failed
    #[error("failed to sample process {pid} ({operation}): {detail}")]
    SamplerFailed {
        pid: u32,
        operation: &'static str,
        detail: String,
    },

    /// Process sampling is not yet implemented for this operating system
    #[error(
        "perf harness sampling is not implemented on {os} yet; planned method: {planned_method}"
    )]
    UnsupportedPlatform {
        os: &'static str,
        planned_method: &'static str,
    },

    /// JSON report serialization failed
    #[error("failed to serialize JSON report: {0}")]
    Json(#[from] serde_json::Error),
}
