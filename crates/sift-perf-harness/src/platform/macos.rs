//! macOS process sampler built on Darwin `proc_pid_rusage(RUSAGE_INFO_V4)`
//!
//! Uses `mach_timebase_info` to convert Mach absolute time ticks from
//! `ri_user_time` and `ri_system_time` into nanoseconds without perturbing the
//! measured `sift` process

use std::{io, mem::MaybeUninit};

use crate::{
    error::HarnessError,
    platform::{PlatformMethod, ProcessSample},
};

/// Documented macOS measurement method
pub(super) const METHOD: PlatformMethod = PlatformMethod {
    os: "macos",
    cpu_method: "proc_pid_rusage(RUSAGE_INFO_V4) ri_user_time + ri_system_time converted via mach_timebase_info",
    wakeups_method: "proc_pid_rusage(RUSAGE_INFO_V4) ri_interrupt_wkups and ri_pkg_idle_wkups deltas",
    memory_method: "proc_pid_rusage(RUSAGE_INFO_V4) ri_resident_size (RSS) and ri_phys_footprint",
    frame_time_method: "sift --perf-probe frames recording iced::window::frames() inter-frame deltas in microseconds",
    caveats: "Apple Silicon uses unified memory so phys_footprint includes Metal GPU surfaces alongside heap; macOS Metal results do not transfer directly to Linux Vulkan or Windows DX12",
};

#[repr(C)]
struct MachTimebaseInfo {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut MachTimebaseInfo) -> libc::c_int;
}

/// Queries `proc_pid_rusage(RUSAGE_INFO_V4)` for `pid`
pub(super) fn sample_process(pid: u32) -> Result<ProcessSample, HarnessError> {
    let raw_pid = i32::try_from(pid).map_err(|_| HarnessError::SamplerFailed {
        pid,
        operation: "pid conversion",
        detail: "process id exceeds i32::MAX".to_owned(),
    })?;

    let timebase = mach_timebase(pid)?;
    let info = rusage_v4(pid, raw_pid)?;

    let cpu_ticks = u128::from(info.ri_user_time).saturating_add(u128::from(info.ri_system_time));
    let cpu_time_ns_wide = cpu_ticks
        .saturating_mul(u128::from(timebase.numer))
        .checked_div(u128::from(timebase.denom))
        .ok_or_else(|| HarnessError::SamplerFailed {
            pid,
            operation: "mach_timebase_info",
            detail: "kernel returned zero timebase denominator".to_owned(),
        })?;
    let cpu_time_ns = u64::try_from(cpu_time_ns_wide).unwrap_or(u64::MAX);

    Ok(ProcessSample {
        cpu_time_ns,
        rss_bytes: info.ri_resident_size,
        phys_footprint_bytes: Some(info.ri_phys_footprint),
        interrupt_wakeups: Some(info.ri_interrupt_wkups),
        pkg_idle_wakeups: Some(info.ri_pkg_idle_wkups),
    })
}

fn mach_timebase(pid: u32) -> Result<MachTimebaseInfo, HarnessError> {
    let mut info = MaybeUninit::<MachTimebaseInfo>::zeroed();
    // SAFETY: `info` is a valid, properly aligned pointer to `MachTimebaseInfo` initialized by libSystem on success
    let rc = unsafe { mach_timebase_info(info.as_mut_ptr()) };
    if rc != 0 {
        return Err(HarnessError::SamplerFailed {
            pid,
            operation: "mach_timebase_info",
            detail: format!("kern_return_t={rc}"),
        });
    }
    // SAFETY: `mach_timebase_info` returned `KERN_SUCCESS` (0) and wrote all fields of `info`
    Ok(unsafe { info.assume_init() })
}

fn rusage_v4(pid: u32, raw_pid: libc::c_int) -> Result<libc::rusage_info_v4, HarnessError> {
    let mut info = MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: `info` points to writable storage sized for `rusage_info_v4`, matching `RUSAGE_INFO_V4`
    let rc =
        unsafe { libc::proc_pid_rusage(raw_pid, libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast()) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        return Err(HarnessError::SamplerFailed {
            pid,
            operation: "proc_pid_rusage(RUSAGE_INFO_V4)",
            detail: err.to_string(),
        });
    }
    // SAFETY: `proc_pid_rusage` returned 0 and populated the `rusage_info_v4` struct
    Ok(unsafe { info.assume_init() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_current_process_with_nonzero_rss() {
        let sample = sample_process(std::process::id()).unwrap();
        assert!(sample.rss_bytes > 0);
        assert!(sample.phys_footprint_bytes.is_some_and(|bytes| bytes > 0));
    }
}
