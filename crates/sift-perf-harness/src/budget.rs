//! ADR 0013 budget definitions and verdict evaluation

use serde::Serialize;

/// Comparison outcome against an ADR 0013 target and hard fail threshold
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetVerdict {
    /// Within the ADR 0013 target
    Pass,
    /// Above the ADR 0013 target, but below the hard fail threshold
    Warn,
    /// Exceeds the ADR 0013 hard fail threshold
    Fail,
}

/// Evaluation of one measured metric against ADR 0013 budgets
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetAssessment {
    pub metric: &'static str,
    pub measured: String,
    pub target: &'static str,
    pub fail_threshold: &'static str,
    pub verdict: BudgetVerdict,
}

/// ADR 0013 target for idle CPU with an open/hidden overlay window (% of one core)
pub const IDLE_CPU_TARGET_PCT: f64 = 0.05;
/// ADR 0013 hard fail threshold for idle CPU with an open/hidden overlay window (% of one core)
pub const IDLE_CPU_FAIL_PCT: f64 = 0.50;

/// ADR 0013 target for active overlay resident memory (MiB)
pub const ACTIVE_RSS_TARGET_MIB: f64 = 110.0;
/// ADR 0013 hard fail threshold for active overlay resident memory (MiB)
pub const ACTIVE_RSS_FAIL_MIB: f64 = 160.0;

/// 60 Hz frame budget in microseconds (16.67 ms)
pub const FRAME_60HZ_BUDGET_US: u64 = 16_670;
/// 120 Hz frame budget in microseconds (8.33 ms)
pub const FRAME_120HZ_BUDGET_US: u64 = 8_330;

/// Classifies a metric where lower values are better
#[must_use]
pub fn evaluate_upper_bound(measured: f64, target: f64, fail: f64) -> BudgetVerdict {
    if measured > fail {
        BudgetVerdict::Fail
    } else if measured > target {
        BudgetVerdict::Warn
    } else {
        BudgetVerdict::Pass
    }
}

/// Evaluates idle CPU, idle redraw count, RSS, and p95 frame time against ADR 0013
#[must_use]
pub fn assess_window_metrics(
    idle_cpu_pct: f64,
    idle_redraws: u64,
    rss_mib: f64,
    frame_p95_us: Option<u64>,
) -> Vec<BudgetAssessment> {
    let mut assessments = vec![
        BudgetAssessment {
            metric: "Idle CPU (window open)",
            measured: format!("{idle_cpu_pct:.4}%"),
            target: "< 0.05%",
            fail_threshold: "> 0.50%",
            verdict: evaluate_upper_bound(idle_cpu_pct, IDLE_CPU_TARGET_PCT, IDLE_CPU_FAIL_PCT),
        },
        BudgetAssessment {
            metric: "Idle redraws (static window)",
            measured: format!("{idle_redraws}"),
            target: "0",
            fail_threshold: ">= 1",
            verdict: if idle_redraws == 0 {
                BudgetVerdict::Pass
            } else {
                BudgetVerdict::Fail
            },
        },
        BudgetAssessment {
            metric: "Active overlay RSS",
            measured: format!("{rss_mib:.2} MiB"),
            target: "< 110 MiB",
            fail_threshold: "> 160 MiB",
            verdict: evaluate_upper_bound(rss_mib, ACTIVE_RSS_TARGET_MIB, ACTIVE_RSS_FAIL_MIB),
        },
    ];

    if let Some(p95_us) = frame_p95_us {
        let p95_ms = crate::stats::u64_to_f64(p95_us) / 1_000.0;
        assessments.push(BudgetAssessment {
            metric: "Frame time p95 (active frames probe)",
            measured: format!("{p95_ms:.2} ms"),
            target: "<= 16.67 ms (60 Hz)",
            fail_threshold: "> 25.00 ms",
            verdict: evaluate_upper_bound(p95_ms, 16.67, 25.0),
        });
    }

    assessments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upper_bound_verdicts_match_thresholds() {
        assert_eq!(evaluate_upper_bound(0.02, 0.05, 0.5), BudgetVerdict::Pass);
        assert_eq!(evaluate_upper_bound(0.10, 0.05, 0.5), BudgetVerdict::Warn);
        assert_eq!(evaluate_upper_bound(0.60, 0.05, 0.5), BudgetVerdict::Fail);
    }

    #[test]
    fn any_idle_redraw_fails_budget() {
        let ok = assess_window_metrics(0.01, 0, 90.0, Some(8_400));
        assert!(ok.iter().all(|row| row.verdict == BudgetVerdict::Pass));

        let bad = assess_window_metrics(0.01, 1, 90.0, None);
        assert_eq!(bad[1].verdict, BudgetVerdict::Fail);
    }
}
