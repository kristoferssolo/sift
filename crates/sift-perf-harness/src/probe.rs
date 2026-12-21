//! Launches `sift` in idle and frame-probe modes and collects OS metrics

use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::{
    budget::{FRAME_60HZ_BUDGET_US, FRAME_120HZ_BUDGET_US},
    error::HarnessError,
    platform::{ProcessSample, sample_process},
    stats::{SummaryStats, summarize_us, u64_to_f64},
};

/// Configuration for a full `sift-perf-harness` run
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RunConfig {
    pub binary_path: String,
    pub settle_secs: u64,
    pub idle_secs: u64,
    pub sample_frames: usize,
}

/// Results from the static idle-window pass
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IdleReport {
    pub settle_secs: u64,
    pub window_secs: f64,
    pub first_view_us: Option<u64>,
    pub startup_view_calls: u64,
    pub idle_window_view_calls: u64,
    pub first_draw_us: Option<u64>,
    pub startup_draw_calls: u64,
    pub idle_window_draw_calls: u64,
    pub cpu_time_ms: f64,
    pub cpu_pct_of_one_core: f64,
    pub interrupt_wakeups_total: Option<u64>,
    pub interrupt_wakeups_per_sec: Option<f64>,
    pub pkg_idle_wakeups_total: Option<u64>,
    pub pkg_idle_wakeups_per_sec: Option<f64>,
    pub rss_mib: f64,
    pub phys_footprint_mib: Option<f64>,
}

/// Results from the active frame-timing pass (`--perf-probe frames`)
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FrameReport {
    pub first_frame_us: Option<u64>,
    pub inter_frame_us: SummaryStats,
    pub frames_over_8_33ms: usize,
    pub frames_over_16_67ms: usize,
}

/// Runs the static idle pass (`--perf-probe idle`) and samples OS counters
///
/// # Errors
///
/// Returns an error if `binary` cannot be launched, exits before the window
/// completes, or the active OS process sampler fails
pub fn run_idle_pass(
    binary: &Path,
    settle_secs: u64,
    idle_secs: u64,
) -> Result<IdleReport, HarnessError> {
    let mut child = Command::new(binary)
        .args(["--perf-probe", "idle"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| HarnessError::ProcessIo {
            path: binary.to_path_buf(),
            source,
        })?;

    let pid = child.id();
    let stdout = child.stdout.take().ok_or_else(|| HarnessError::Protocol {
        phase: "idle",
        detail: "stdout pipe unavailable".to_owned(),
    })?;

    let view_calls = Arc::new(AtomicU64::new(0));
    let first_view_us = Arc::new(AtomicU64::new(u64::MAX));
    let draw_calls = Arc::new(AtomicU64::new(0));
    let first_draw_us = Arc::new(AtomicU64::new(u64::MAX));
    let reader_views = Arc::clone(&view_calls);
    let reader_first_view = Arc::clone(&first_view_us);
    let reader_draws = Arc::clone(&draw_calls);
    let reader_first_draw = Arc::clone(&first_draw_us);
    let reader_handle = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some((seq, elapsed_us)) = parse_counter_marker(&line, "SIFT_PERF view ") {
                reader_views.store(seq, Ordering::Relaxed);
                let _ = reader_first_view.compare_exchange(
                    u64::MAX,
                    elapsed_us,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            } else if let Some((seq, elapsed_us)) = parse_counter_marker(&line, "SIFT_PERF draw ") {
                reader_draws.store(seq, Ordering::Relaxed);
                let _ = reader_first_draw.compare_exchange(
                    u64::MAX,
                    elapsed_us,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            }
        }
    });

    let result = measure_idle_window(
        &mut child,
        pid,
        settle_secs,
        idle_secs,
        &view_calls,
        &draw_calls,
    );
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader_handle.join();

    let snapshot = result?;
    let first_view = match first_view_us.load(Ordering::Relaxed) {
        u64::MAX => None,
        value => Some(value),
    };
    let first_draw = match first_draw_us.load(Ordering::Relaxed) {
        u64::MAX => None,
        value => Some(value),
    };

    Ok(build_idle_report(
        settle_secs,
        first_view,
        first_draw,
        snapshot,
    ))
}

/// Runs the active frame-timing pass (`--perf-probe frames`)
///
/// # Errors
///
/// Returns an error if `binary` cannot be launched, exits unsuccessfully,
/// times out, or emits invalid `SIFT_PERF` markers
pub fn run_frames_pass(binary: &Path, sample_frames: usize) -> Result<FrameReport, HarnessError> {
    let mut child = Command::new(binary)
        .args([
            "--perf-probe",
            "frames",
            "--perf-frames",
            &sample_frames.to_string(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| HarnessError::ProcessIo {
            path: binary.to_path_buf(),
            source,
        })?;

    let stdout = child.stdout.take().ok_or_else(|| HarnessError::Protocol {
        phase: "frames",
        detail: "stdout pipe unavailable".to_owned(),
    })?;

    let reader_handle = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        reader.lines().map_while(Result::ok).collect::<Vec<_>>()
    });

    // Generous timeout: at 30 Hz, 120 frames takes ~4 s; allow at least 20 s
    let timeout_secs = u64::try_from(sample_frames)
        .unwrap_or(120)
        .saturating_div(10)
        .max(20);
    let timeout = Duration::from_secs(timeout_secs);
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|source| HarnessError::ProcessIo {
            path: binary.to_path_buf(),
            source,
        })? {
            if !status.success() {
                let _ = reader_handle.join();
                return Err(HarnessError::PrematureExit {
                    phase: "frames",
                    detail: format!("exit status {status}"),
                });
            }
            break;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader_handle.join();
            return Err(HarnessError::Timeout {
                phase: "frames",
                timeout_secs,
            });
        }
        thread::sleep(Duration::from_millis(25));
    }

    let lines = reader_handle.join().unwrap_or_default();
    parse_frames_output(&lines)
}

#[derive(Clone, Copy)]
struct IdleWindowSnapshot {
    before: ProcessSample,
    after: ProcessSample,
    window_elapsed: Duration,
    views_start: u64,
    views_end: u64,
    draws_start: u64,
    draws_end: u64,
}

fn measure_idle_window(
    child: &mut Child,
    pid: u32,
    settle_secs: u64,
    idle_secs: u64,
    view_calls: &AtomicU64,
    draw_calls: &AtomicU64,
) -> Result<IdleWindowSnapshot, HarnessError> {
    sleep_checking_alive(child, Duration::from_secs(settle_secs), "idle settle")?;
    let views_start = view_calls.load(Ordering::Relaxed);
    let draws_start = draw_calls.load(Ordering::Relaxed);
    let before = sample_process(pid)?;
    let window_start = Instant::now();

    sleep_checking_alive(child, Duration::from_secs(idle_secs), "idle sample")?;
    let after = sample_process(pid)?;
    let window_elapsed = window_start.elapsed();
    let views_end = view_calls.load(Ordering::Relaxed);
    let draws_end = draw_calls.load(Ordering::Relaxed);

    Ok(IdleWindowSnapshot {
        before,
        after,
        window_elapsed,
        views_start,
        views_end,
        draws_start,
        draws_end,
    })
}

fn sleep_checking_alive(
    child: &mut Child,
    duration: Duration,
    phase: &'static str,
) -> Result<(), HarnessError> {
    let started = Instant::now();
    while started.elapsed() < duration {
        if let Some(status) = child.try_wait().map_err(|source| HarnessError::ProcessIo {
            path: Path::new("sift").to_path_buf(),
            source,
        })? {
            return Err(HarnessError::PrematureExit {
                phase,
                detail: format!("exit status {status}"),
            });
        }
        let remaining = duration.saturating_sub(started.elapsed());
        thread::sleep(remaining.min(Duration::from_millis(100)));
    }
    Ok(())
}

fn build_idle_report(
    settle_secs: u64,
    first_view_us: Option<u64>,
    first_draw_us: Option<u64>,
    snapshot: IdleWindowSnapshot,
) -> IdleReport {
    const BYTES_PER_MIB: f64 = 1_048_576.0;
    let IdleWindowSnapshot {
        before,
        after,
        window_elapsed,
        views_start,
        views_end,
        draws_start,
        draws_end,
    } = snapshot;
    let window_secs = window_elapsed.as_secs_f64().max(f64::EPSILON);
    let cpu_delta_ns = after.cpu_time_ns.saturating_sub(before.cpu_time_ns);
    let cpu_time_ms = u64_to_f64(cpu_delta_ns) / 1_000_000.0;
    let cpu_pct_of_one_core = (u64_to_f64(cpu_delta_ns) / (window_secs * 1_000_000_000.0)) * 100.0;

    let interrupt_wakeups_total = before
        .interrupt_wakeups
        .zip(after.interrupt_wakeups)
        .map(|(start, end)| end.saturating_sub(start));
    let interrupt_wakeups_per_sec =
        interrupt_wakeups_total.map(|total| u64_to_f64(total) / window_secs);

    let pkg_idle_wakeups_total = before
        .pkg_idle_wakeups
        .zip(after.pkg_idle_wakeups)
        .map(|(start, end)| end.saturating_sub(start));
    let pkg_idle_wakeups_per_sec =
        pkg_idle_wakeups_total.map(|total| u64_to_f64(total) / window_secs);

    IdleReport {
        settle_secs,
        window_secs,
        first_view_us,
        startup_view_calls: views_start,
        idle_window_view_calls: views_end.saturating_sub(views_start),
        first_draw_us,
        startup_draw_calls: draws_start,
        idle_window_draw_calls: draws_end.saturating_sub(draws_start),
        cpu_time_ms,
        cpu_pct_of_one_core,
        interrupt_wakeups_total,
        interrupt_wakeups_per_sec,
        pkg_idle_wakeups_total,
        pkg_idle_wakeups_per_sec,
        rss_mib: u64_to_f64(after.rss_bytes) / BYTES_PER_MIB,
        phys_footprint_mib: after
            .phys_footprint_bytes
            .map(|bytes| u64_to_f64(bytes) / BYTES_PER_MIB),
    }
}

fn parse_counter_marker(line: &str, prefix: &str) -> Option<(u64, u64)> {
    let rest = line.strip_prefix(prefix)?;
    let mut seq = None;
    let mut elapsed_us = None;
    for token in rest.split_whitespace() {
        if let Some(value) = token.strip_prefix("seq=") {
            seq = value.parse::<u64>().ok();
        } else if let Some(value) = token.strip_prefix("elapsed_us=") {
            elapsed_us = value.parse::<u64>().ok();
        }
    }
    seq.zip(elapsed_us)
}

fn parse_frames_output(lines: &[String]) -> Result<FrameReport, HarnessError> {
    let mut first_frame_us = None;
    let mut deltas = Vec::new();
    let mut saw_frames_line = false;

    for line in lines {
        if let Some(value) = line.strip_prefix("SIFT_PERF first_frame_us=") {
            first_frame_us =
                Some(
                    value
                        .trim()
                        .parse::<u64>()
                        .map_err(|err| HarnessError::Protocol {
                            phase: "frames",
                            detail: format!("invalid first_frame_us `{value}`: {err}"),
                        })?,
                );
        } else if let Some(csv) = line.strip_prefix("SIFT_PERF frames_us=") {
            saw_frames_line = true;
            for item in csv.split(',').filter(|s| !s.trim().is_empty()) {
                let parsed = item
                    .trim()
                    .parse::<u64>()
                    .map_err(|err| HarnessError::Protocol {
                        phase: "frames",
                        detail: format!("invalid frame delta `{item}`: {err}"),
                    })?;
                deltas.push(parsed);
            }
        }
    }

    if !saw_frames_line {
        return Err(HarnessError::Protocol {
            phase: "frames",
            detail: "missing `SIFT_PERF frames_us=` marker on stdout".to_owned(),
        });
    }

    let inter_frame_us = summarize_us(&deltas).ok_or_else(|| HarnessError::Protocol {
        phase: "frames",
        detail: "no inter-frame samples recorded".to_owned(),
    })?;
    let frames_over_8_33ms = deltas
        .iter()
        .filter(|&&d| d > FRAME_120HZ_BUDGET_US)
        .count();
    let frames_over_16_67ms = deltas.iter().filter(|&&d| d > FRAME_60HZ_BUDGET_US).count();

    Ok(FrameReport {
        first_frame_us,
        inter_frame_us,
        frames_over_8_33ms,
        frames_over_16_67ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_view_and_draw_marker_lines() {
        assert_eq!(
            parse_counter_marker("SIFT_PERF view seq=1 elapsed_us=42150", "SIFT_PERF view "),
            Some((1, 42_150))
        );
        assert_eq!(
            parse_counter_marker("SIFT_PERF draw seq=4 elapsed_us=51200", "SIFT_PERF draw "),
            Some((4, 51_200))
        );
        assert_eq!(
            parse_counter_marker("unrelated log line", "SIFT_PERF draw "),
            None
        );
    }

    #[test]
    fn parses_frames_probe_output() {
        let lines = vec![
            "SIFT_PERF first_frame_us=120000".to_owned(),
            "SIFT_PERF frames_us=8300,8350,17000,8320".to_owned(),
        ];
        let report = parse_frames_output(&lines).unwrap();
        assert_eq!(report.first_frame_us, Some(120_000));
        assert_eq!(report.inter_frame_us.samples, 4);
        assert_eq!(report.inter_frame_us.min_us, 8_300);
        assert_eq!(report.inter_frame_us.max_us, 17_000);
        assert_eq!(report.frames_over_8_33ms, 2);
        assert_eq!(report.frames_over_16_67ms, 1);
    }
}
