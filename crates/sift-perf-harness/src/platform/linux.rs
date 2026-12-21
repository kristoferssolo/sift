//! Planned Linux process sampler stub
//!
//! Linux measurement implementation is deferred until the Linux overlay backend
//! and container/seat harness land (P3/P4/G1). Planned method:
//!
//! - **CPU:** delta of `utime + stime` from `/proc/<pid>/stat`, scaled to
//!   nanoseconds via `sysconf(_SC_CLK_TCK)`.
//! - **Wakeups:** delta of `voluntary_ctxt_switches` in `/proc/<pid>/status`
//!   plus optional `perf_event_open` / `perf stat` software wakeup counters.
//! - **Memory:** `Rss`, `Pss`, and `Private_Dirty` from
//!   `/proc/<pid>/smaps_rollup`, paired with DRM `fdinfo` (`drm-memory-vram`,
//!   `drm-engine-render`) on Linux kernel `>= 6.1`.
//! - **Frame times:** `sift --perf-probe frames` (`iced::window::frames()`
//!   inter-frame deltas) supplemented by compositor frame timing on live seats.

use crate::{
    error::HarnessError,
    platform::{PlatformMethod, ProcessSample},
};

/// Documented planned Linux measurement method
pub(super) const METHOD: PlatformMethod = PlatformMethod {
    os: "linux",
    cpu_method: "planned: /proc/<pid>/stat (utime + stime scaled by _SC_CLK_TCK)",
    wakeups_method: "planned: /proc/<pid>/status (voluntary_ctxt_switches) and perf software wakeups",
    memory_method: "planned: /proc/<pid>/smaps_rollup (Rss, Pss, Private_Dirty) and DRM fdinfo VRAM",
    frame_time_method: "sift --perf-probe frames (iced::window::frames) plus compositor verification",
    caveats: "Linux resource sampling is a stub until Linux overlay measurement runs on ghost (P3/P4/G1)",
};

/// Stub returning [`HarnessError::UnsupportedPlatform`] with the planned Linux method
pub(super) const fn sample_process(_pid: u32) -> Result<ProcessSample, HarnessError> {
    Err(HarnessError::UnsupportedPlatform {
        os: "linux",
        planned_method: "/proc/<pid>/stat, /proc/<pid>/smaps_rollup, /proc/<pid>/status, perf and DRM fdinfo",
    })
}
