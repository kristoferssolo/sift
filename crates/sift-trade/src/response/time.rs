//! Listing times, which the API writes as UTC RFC 3339 timestamps

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// When a listing was indexed, in whole seconds since the Unix epoch
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub struct ListedAt(u64);

impl ListedAt {
    #[must_use]
    pub const fn from_unix_seconds(seconds: u64) -> Self {
        Self(seconds)
    }

    #[must_use]
    pub const fn unix_seconds(self) -> u64 {
        self.0
    }

    #[must_use]
    pub fn to_system_time(self) -> Option<SystemTime> {
        UNIX_EPOCH.checked_add(Duration::from_secs(self.0))
    }

    /// Parse `2026-12-20T18:47:51Z`; fractional seconds are dropped and the
    /// offset must be UTC
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text
            .strip_suffix('Z')
            .or_else(|| text.strip_suffix("+00:00"))?;
        let rest = rest.split_once('.').map_or(rest, |(whole, fraction)| {
            if fraction.bytes().all(|b| b.is_ascii_digit()) && !fraction.is_empty() {
                whole
            } else {
                // Leaves a dot behind so the field check below fails
                rest
            }
        });
        let (date, clock) = rest.split_once('T')?;
        let [year, month, day] = fields(date, '-', [4, 2, 2])?;
        let [hour, minute, second] = fields(clock, ':', [2, 2, 2])?;
        if !(1970..=9999).contains(&year) || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        let days = days_since_epoch(year, month, day)?;
        let seconds = days
            .checked_mul(86_400)?
            .checked_add(hour.checked_mul(3600)?)?
            .checked_add(minute.checked_mul(60)?)?
            .checked_add(second)?;
        Some(Self(seconds))
    }
}

/// Three fixed-width decimal fields joined by `separator`
fn fields(text: &str, separator: char, widths: [usize; 3]) -> Option<[u64; 3]> {
    let mut parts = text.split(separator);
    let mut values = [0; 3];
    for (value, width) in values.iter_mut().zip(widths) {
        let part = parts.next()?;
        if part.len() != width || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(values)
}

const fn is_leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

/// Leap years in `1..=year`
fn leaps_through(year: u64) -> Option<u64> {
    (year / 4).checked_sub(year / 100)?.checked_add(year / 400)
}

fn days_since_epoch(year: u64, month: u64, day: u64) -> Option<u64> {
    const BEFORE_MONTH: [u64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    const IN_MONTH: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let index = usize::try_from(month.checked_sub(1)?).ok()?;
    let leap = is_leap(year);
    let length = IN_MONTH
        .get(index)?
        .checked_add(u64::from(leap && month == 2))?;
    if day == 0 || day > length {
        return None;
    }
    let years = year.checked_sub(1970)?;
    let leap_days = leaps_through(year.checked_sub(1)?)?.checked_sub(leaps_through(1969)?)?;
    years
        .checked_mul(365)?
        .checked_add(leap_days)?
        .checked_add(*BEFORE_MONTH.get(index)?)?
        .checked_add(u64::from(leap && month > 2))?
        .checked_add(day.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamps_parse_to_unix_seconds() {
        let at = |text| ListedAt::parse(text).map(ListedAt::unix_seconds);
        assert_eq!(at("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(at("2026-01-06T18:47:51Z"), Some(1_767_725_271));
        assert_eq!(at("2024-02-29T12:00:00.250Z"), Some(1_709_208_000));
        assert_eq!(at("2026-12-21T00:00:00+00:00"), Some(1_797_811_200));
    }

    #[test]
    fn other_shapes_are_rejected() {
        for text in [
            "",
            "2026-01-06 18:47:51Z",
            "2026-01-06T18:47:51",
            "2026-01-06T18:47:51+02:00",
            "2025-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-01-06T24:00:00Z",
            "1969-12-31T23:59:59Z",
            "2026-01-06T18:47:51.Z",
            "+026-01-06T18:47:51Z",
        ] {
            assert_eq!(ListedAt::parse(text), None, "{text:?}");
        }
    }
}
