//! Layer 7 performance measurement harness for the compiled `sift` binary
//!
//! Launches `sift`, samples OS resource counters (idle CPU, wakeups, RSS and
//! physical footprint) plus frame timing via `sift`'s opt-in `--perf-probe`
//! flags, and compares results against [ADR 0013](../../docs/adr/0013-performance-budgets.md)

pub mod budget;
pub mod error;
pub mod platform;
pub mod probe;
pub mod stats;

use std::{fmt::Write as _, path::Path};

use serde::Serialize;

use crate::{
    budget::{BudgetAssessment, BudgetVerdict, assess_window_metrics},
    error::HarnessError,
    platform::{PlatformMethod, current_method},
    probe::{FrameReport, IdleReport, RunConfig, run_frames_pass, run_idle_pass},
    stats::u64_to_f64,
};

/// Complete performance report emitted by `sift-perf-harness`
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PerfReport {
    pub config: RunConfig,
    pub method: PlatformMethod,
    pub idle: IdleReport,
    pub frames: FrameReport,
    pub budgets: Vec<BudgetAssessment>,
}

/// Runs the idle and frame-timing passes against `binary` and builds a [`PerfReport`]
///
/// # Errors
///
/// Returns an error if `binary` is missing, the active OS sampler is unimplemented
/// or fails, or `sift` fails to emit valid perf probe telemetry
pub fn run_harness(
    binary: &Path,
    settle_secs: u64,
    idle_secs: u64,
    sample_frames: usize,
) -> Result<PerfReport, HarnessError> {
    if !binary.is_file() {
        return Err(HarnessError::BinaryNotFound {
            path: binary.to_path_buf(),
        });
    }

    let method = current_method();
    let idle = run_idle_pass(binary, settle_secs, idle_secs)?;
    let frames = run_frames_pass(binary, sample_frames)?;
    let budgets = assess_window_metrics(
        idle.cpu_pct_of_one_core,
        idle.idle_window_draw_calls,
        idle.rss_mib,
        Some(frames.inter_frame_us.p95_us),
    );

    Ok(PerfReport {
        config: RunConfig {
            binary_path: binary.display().to_string(),
            settle_secs,
            idle_secs,
            sample_frames,
        },
        method,
        idle,
        frames,
        budgets,
    })
}

/// Formats a [`PerfReport`] as a concise human-readable Markdown summary
#[must_use]
pub fn format_report_text(report: &PerfReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Sift performance report ({})", report.method.os);
    let _ = writeln!(out);
    let _ = writeln!(out, "- Binary: `{}`", report.config.binary_path);
    let _ = writeln!(
        out,
        "- Idle window: {:.2} s (after {} s settle)",
        report.idle.window_secs, report.idle.settle_secs
    );
    let _ = writeln!(out, "- CPU method: {}", report.method.cpu_method);
    let _ = writeln!(out, "- Wakeups method: {}", report.method.wakeups_method);
    let _ = writeln!(out, "- Memory method: {}", report.method.memory_method);
    let _ = writeln!(
        out,
        "- Frame time method: {}",
        report.method.frame_time_method
    );
    let _ = writeln!(out, "- Caveats: {}", report.method.caveats);

    write_idle_section(&mut out, &report.idle);
    write_frames_section(&mut out, &report.frames);
    write_budget_section(&mut out, &report.budgets);
    out
}

fn write_idle_section(out: &mut String, idle: &IdleReport) {
    let _ = writeln!(out);
    let _ = writeln!(out, "## Idle measurements");
    let _ = writeln!(
        out,
        "- CPU: {:.4}% of 1 core ({:.2} ms over {:.2} s)",
        idle.cpu_pct_of_one_core, idle.cpu_time_ms, idle.window_secs
    );
    if let (Some(total), Some(rate)) =
        (idle.interrupt_wakeups_total, idle.interrupt_wakeups_per_sec)
    {
        let _ = writeln!(out, "- Interrupt wakeups: {total} ({rate:.2}/s)");
    }
    if let (Some(total), Some(rate)) = (idle.pkg_idle_wakeups_total, idle.pkg_idle_wakeups_per_sec)
    {
        let _ = writeln!(out, "- Package idle wakeups: {total} ({rate:.2}/s)");
    }
    let _ = writeln!(out, "- RSS: {:.2} MiB", idle.rss_mib);
    if let Some(phys) = idle.phys_footprint_mib {
        let _ = writeln!(out, "- Physical footprint: {phys:.2} MiB");
    }
    let _ = writeln!(
        out,
        "- Draw calls (redraws): {} during settle, {} during idle window",
        idle.startup_draw_calls, idle.idle_window_draw_calls
    );
    let _ = writeln!(
        out,
        "- View calls (diagnostic): {} during settle, {} during idle window",
        idle.startup_view_calls, idle.idle_window_view_calls
    );
    if let Some(first_draw_us) = idle.first_draw_us {
        let _ = writeln!(
            out,
            "- Startup to first draw: {:.2} ms",
            u64_to_f64(first_draw_us) / 1_000.0
        );
    }
    if let Some(first_view_us) = idle.first_view_us {
        let _ = writeln!(
            out,
            "- Startup to first view: {:.2} ms",
            u64_to_f64(first_view_us) / 1_000.0
        );
    }
}

fn write_frames_section(out: &mut String, frames: &FrameReport) {
    let _ = writeln!(out);
    let _ = writeln!(out, "## Frame times (active probe)");
    if let Some(first_frame_us) = frames.first_frame_us {
        let _ = writeln!(
            out,
            "- Startup to first frame: {:.2} ms",
            u64_to_f64(first_frame_us) / 1_000.0
        );
    }
    let stats = frames.inter_frame_us;
    let _ = writeln!(
        out,
        "- Inter-frame delta (n={}): min {:.2} ms, p50 {:.2} ms, mean {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
        stats.samples,
        u64_to_f64(stats.min_us) / 1_000.0,
        u64_to_f64(stats.p50_us) / 1_000.0,
        stats.mean_us / 1_000.0,
        u64_to_f64(stats.p95_us) / 1_000.0,
        u64_to_f64(stats.p99_us) / 1_000.0,
        u64_to_f64(stats.max_us) / 1_000.0,
    );
    let _ = writeln!(
        out,
        "- Frames over 8.33 ms: {}, over 16.67 ms: {}",
        frames.frames_over_8_33ms, frames.frames_over_16_67ms
    );
}

fn write_budget_section(out: &mut String, budgets: &[BudgetAssessment]) {
    let _ = writeln!(out);
    let _ = writeln!(out, "## ADR 0013 budget comparison");
    let _ = writeln!(out, "| Metric | Measured | Target | Fail | Verdict |");
    let _ = writeln!(out, "| --- | --- | --- | --- | --- |");
    for row in budgets {
        let verdict = match row.verdict {
            BudgetVerdict::Pass => "PASS",
            BudgetVerdict::Warn => "WARN",
            BudgetVerdict::Fail => "FAIL",
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            row.metric, row.measured, row.target, row.fail_threshold, verdict
        );
    }
}
