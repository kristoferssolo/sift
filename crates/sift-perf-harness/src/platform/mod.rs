//! OS-specific process samplers and documented measurement methods

use serde::Serialize;

use crate::error::HarnessError;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Point-in-time OS resource snapshot for a running `sift` process
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ProcessSample {
    /// Cumulative user + kernel CPU time in nanoseconds
    pub cpu_time_ns: u64,
    /// Resident set size in bytes
    pub rss_bytes: u64,
    /// Platform physical footprint in bytes when available (macOS `ri_phys_footprint`)
    pub phys_footprint_bytes: Option<u64>,
    /// Cumulative interrupt wakeups when reported by the OS
    pub interrupt_wakeups: Option<u64>,
    /// Cumulative package idle wakeups when reported by the OS
    pub pkg_idle_wakeups: Option<u64>,
}

/// Metadata describing how metrics are gathered on the active operating system
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PlatformMethod {
    pub os: &'static str,
    pub cpu_method: &'static str,
    pub wakeups_method: &'static str,
    pub memory_method: &'static str,
    pub frame_time_method: &'static str,
    pub caveats: &'static str,
}

/// Returns the documented measurement method for the current operating system
#[must_use]
pub const fn current_method() -> PlatformMethod {
    #[cfg(target_os = "macos")]
    {
        macos::METHOD
    }
    #[cfg(target_os = "linux")]
    {
        linux::METHOD
    }
    #[cfg(target_os = "windows")]
    {
        windows::METHOD
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        PlatformMethod {
            os: std::env::consts::OS,
            cpu_method: "unsupported",
            wakeups_method: "unsupported",
            memory_method: "unsupported",
            frame_time_method: "sift --perf-probe frames (iced::window::frames)",
            caveats: "No OS resource sampler implemented for this target",
        }
    }
}

/// Captures an OS resource snapshot for `pid`
///
/// # Errors
///
/// Returns [`HarnessError::UnsupportedPlatform`] on platforms with stub samplers,
/// or [`HarnessError::SamplerFailed`] if the OS query fails
#[cfg_attr(
    not(target_os = "macos"),
    expect(
        clippy::missing_const_for_fn,
        reason = "macOS implementation invokes Darwin proc_pid_rusage FFI; Linux and Windows stubs are temporary"
    )
)]
pub fn sample_process(pid: u32) -> Result<ProcessSample, HarnessError> {
    #[cfg(target_os = "macos")]
    {
        macos::sample_process(pid)
    }
    #[cfg(target_os = "linux")]
    {
        linux::sample_process(pid)
    }
    #[cfg(target_os = "windows")]
    {
        windows::sample_process(pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = pid;
        Err(HarnessError::UnsupportedPlatform {
            os: std::env::consts::OS,
            planned_method: "none",
        })
    }
}
