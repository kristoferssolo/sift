//! Planned Windows process sampler stub
//!
//! Windows measurement implementation is deferred until the Windows overlay
//! backend and live hardware gate arrive (P5/B15). Planned method:
//!
//! - **CPU:** delta of `lpKernelTime + lpUserTime` (100 ns ticks) from Win32
//!   `GetProcessTimes`.
//! - **Wakeups:** ETW (Event Tracing for Windows) `CSwitch` / timer wakeup
//!   events recorded via Windows Performance Recorder (WPR) / WPA.
//! - **Memory:** `WorkingSetSize` and `PrivateUsage` from
//!   `GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX`), plus dedicated GPU
//!   VRAM from DXGI `IDXGIAdapter3::QueryVideoMemoryInfo`.
//! - **Frame times:** `sift --perf-probe frames` cross-checked against ETW /
//!   `PresentMon` DXGI present events (confirming zero presents while static).

use crate::{
    error::HarnessError,
    platform::{PlatformMethod, ProcessSample},
};

/// Documented planned Windows measurement method
pub(super) const METHOD: PlatformMethod = PlatformMethod {
    os: "windows",
    cpu_method: "planned: Win32 GetProcessTimes (100 ns user + kernel ticks)",
    wakeups_method: "planned: ETW CSwitch and timer wakeups via WPR/WPA",
    memory_method: "planned: GetProcessMemoryInfo (WorkingSetSize, PrivateUsage) and DXGI QueryVideoMemoryInfo",
    frame_time_method: "sift --perf-probe frames cross-checked with ETW / PresentMon",
    caveats: "Windows resource sampling is a stub until Windows overlay measurement runs on Windows hardware (P5/B15)",
};

/// Stub returning [`HarnessError::UnsupportedPlatform`] with the planned Windows method
pub(super) const fn sample_process(_pid: u32) -> Result<ProcessSample, HarnessError> {
    Err(HarnessError::UnsupportedPlatform {
        os: "windows",
        planned_method: "GetProcessTimes, GetProcessMemoryInfo, DXGI QueryVideoMemoryInfo and ETW/PresentMon",
    })
}
