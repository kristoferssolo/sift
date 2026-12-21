//! Summary statistics over microsecond timing samples

use serde::Serialize;

/// Percentiles and spread for a non-empty sequence of microsecond samples
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SummaryStats {
    pub samples: usize,
    pub min_us: u64,
    pub p50_us: u64,
    pub mean_us: f64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

/// Converts a `u64` to `f64` without `as` casts by splitting into 32-bit halves
#[must_use]
pub fn u64_to_f64(value: u64) -> f64 {
    const TWO_POW_32: f64 = 4_294_967_296.0;
    let high = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    f64::from(high).mul_add(TWO_POW_32, f64::from(low))
}

/// Converts a `usize` to `f64` without `as` casts
#[must_use]
pub fn usize_to_f64(value: usize) -> f64 {
    let wide = u64::try_from(value).unwrap_or(u64::MAX);
    u64_to_f64(wide)
}

/// Computes percentile summary statistics over a slice of microsecond samples
///
/// Returns `None` when `values` is empty
#[must_use]
pub fn summarize_us(values: &[u64]) -> Option<SummaryStats> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();

    let min_us = *sorted.first()?;
    let max_us = *sorted.last()?;
    let p50_us = percentile(&sorted, 50)?;
    let p95_us = percentile(&sorted, 95)?;
    let p99_us = percentile(&sorted, 99)?;

    let sum = sorted
        .iter()
        .fold(0_u128, |acc, &v| acc.saturating_add(u128::from(v)));
    let mean_us = u128_to_f64(sum) / usize_to_f64(sorted.len());

    Some(SummaryStats {
        samples: sorted.len(),
        min_us,
        p50_us,
        mean_us,
        p95_us,
        p99_us,
        max_us,
    })
}

fn u128_to_f64(value: u128) -> f64 {
    const TWO_POW_64: f64 = 18_446_744_073_709_551_616.0;
    let high = u64::try_from(value >> 64).unwrap_or(u64::MAX);
    let low = u64::try_from(value & u128::from(u64::MAX)).unwrap_or(u64::MAX);
    u64_to_f64(high).mul_add(TWO_POW_64, u64_to_f64(low))
}

fn percentile(sorted: &[u64], pct: usize) -> Option<u64> {
    let last = sorted.len().checked_sub(1)?;
    let scaled = last.saturating_mul(pct);
    let index = scaled.checked_div(100)?;
    sorted.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_slice_returns_none() {
        assert_eq!(summarize_us(&[]), None);
    }

    #[test]
    fn computes_percentiles_and_mean_on_unsorted_samples() {
        let samples = [100, 10, 50, 90, 20, 80, 30, 70, 40, 60];
        let stats = summarize_us(&samples).unwrap();
        assert_eq!(stats.samples, 10);
        assert_eq!(stats.min_us, 10);
        assert_eq!(stats.max_us, 100);
        assert_eq!(stats.p50_us, 50);
        assert_eq!(stats.p95_us, 90);
        assert_eq!(stats.p99_us, 90);
        assert!((stats.mean_us - 55.0).abs() < 1e-9);
    }

    #[test]
    fn u64_to_f64_preserves_high_and_low_words() {
        let value = (1_u64 << 40) + 12345;
        assert!((u64_to_f64(value) - 1_099_511_640_121.0).abs() < 1.0);
    }
}
