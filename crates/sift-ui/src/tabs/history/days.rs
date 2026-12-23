//! The days checks are grouped by and the times their rows show
//!
//! Each check brings the UTC offset of its own time, so a check from before
//! a clock change keeps the time the user saw.

use sift_core::history::PastCheck;

use crate::tabs::price::clock;

const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// A check younger than this, in seconds, is from just now
const JUST_NOW: u64 = 120;

/// The last year a heading names
const LAST_YEAR: i64 = 9999;

/// The time the tab shows and the local day it is on
#[derive(Clone, Copy, Debug)]
pub(super) struct Today {
    now: u64,
    utc_offset: i64,
    day: i64,
}

/// `at` in seconds of the local wall clock since 1970
fn local(at: u64, utc_offset: i64) -> i64 {
    let at = i64::try_from(at).unwrap_or(i64::MAX);
    at.saturating_add(utc_offset)
}

impl Today {
    pub(super) fn new(now: u64, utc_offset: i64) -> Self {
        Self {
            now,
            utc_offset,
            day: local(now, utc_offset).div_euclid(DAY),
        }
    }

    /// The local day of `check` since 1970; one ahead of the clock counts as
    /// today
    pub(super) fn day_of(self, check: &PastCheck) -> i64 {
        let day = local(check.at, check.utc_offset).div_euclid(DAY);
        day.min(self.day)
    }

    /// The heading above the checks of `day`
    pub(super) fn heading(self, day: i64) -> String {
        match self.day.saturating_sub(day) {
            0 => "Today".to_owned(),
            1 => "Yesterday".to_owned(),
            _ => date(day, self.day),
        }
    }

    /// How long ago a check of today was, or the time of an earlier one
    pub(super) fn time(self, check: &PastCheck) -> String {
        if self.day_of(check) != self.day {
            let second = local(check.at, check.utc_offset).rem_euclid(DAY);
            return format!("{:02}:{:02}", second / HOUR, second % HOUR / MINUTE);
        }
        if self.now.saturating_sub(check.at) < JUST_NOW {
            return "Just now".to_owned();
        }
        clock::age(check.at, self.now)
    }

    /// When a heading or time of `checks` next reads differently
    pub(super) fn next_tick<'a>(self, checks: impl Iterator<Item = &'a PastCheck>) -> Option<u64> {
        let mut checks = checks.peekable();
        checks.peek()?;
        let today = checks.take_while(|check| self.day_of(check) == self.day);
        let ages = clock::ages_change(today.map(|check| check.at), self.now);
        ages.into_iter().chain(self.midnight()).min()
    }

    /// When the next day starts
    fn midnight(self) -> Option<u64> {
        let passed = local(self.now, self.utc_offset).rem_euclid(DAY);
        let left = u64::try_from(DAY.saturating_sub(passed)).ok()?;
        Some(self.now.saturating_add(left))
    }
}

/// `day` as `19 Dec`, with its year unless that is the year of `today`
fn date(day: i64, today: i64) -> String {
    let (year, month, day) = calendar(day);
    if year == calendar(today).0 {
        format!("{day} {month}")
    } else {
        format!("{day} {month} {year}")
    }
}

/// The year, month and day of the month of a day since 1970
fn calendar(day: i64) -> (i64, &'static str, i64) {
    let mut left = day.max(0);
    for year in 1970..LAST_YEAR {
        for (month, days) in months(year) {
            if left < days {
                return (year, month, left.saturating_add(1));
            }
            left = left.saturating_sub(days);
        }
    }
    (LAST_YEAR, "Dec", 31)
}

const fn months(year: i64) -> [(&'static str, i64); 12] {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    [
        ("Jan", 31),
        ("Feb", if leap { 29 } else { 28 }),
        ("Mar", 31),
        ("Apr", 30),
        ("May", 31),
        ("Jun", 30),
        ("Jul", 31),
        ("Aug", 31),
        ("Sep", 30),
        ("Oct", 31),
        ("Nov", 30),
        ("Dec", 31),
    ]
}

#[cfg(test)]
mod tests {
    use std::slice;

    use sift_core::history::EntryId;

    use super::*;

    /// 2026-12-21 16:20 UTC
    const NOW: u64 = 1_797_870_000;
    /// Two hours east of UTC
    const EAST: i64 = 7200;

    fn check(at: u64, utc_offset: i64) -> PastCheck {
        PastCheck {
            id: EntryId(1),
            name: "Divine Orb".to_owned(),
            base: None,
            price: None,
            at,
            utc_offset,
            unreadable: false,
        }
    }

    /// The heading and time of a check this many seconds ago
    fn shown(today: Today, ago: u64) -> (String, String) {
        let check = check(NOW.saturating_sub(ago), today.utc_offset);
        let heading = today.heading(today.day_of(&check));
        (heading, today.time(&check))
    }

    #[test]
    fn checks_show_under_their_local_day() {
        // It is 18:20, so the day started 18 hours and 20 minutes ago
        let today = Today::new(NOW, EAST);
        let midnight = 18 * 3600 + 20 * 60;
        for (ago, heading, time) in [
            (0, "Today", "Just now"),
            (119, "Today", "Just now"),
            (120, "Today", "2 min ago"),
            (midnight, "Today", "18 hr ago"),
            (midnight + 1, "Yesterday", "23:59"),
            (midnight + 86_400, "Yesterday", "00:00"),
            (midnight + 86_401, "19 Dec", "23:59"),
            (356 * 86_400, "30 Dec 2025", "18:20"),
        ] {
            let expected = (heading.to_owned(), time.to_owned());
            assert_eq!(shown(today, ago), expected, "{ago}");
        }
    }

    #[test]
    fn a_check_keeps_the_offset_of_its_own_time() {
        // Checked at 23:30 before the clocks went back an hour
        let today = Today::new(NOW, 3600);
        let summer = check(NOW - 17 * 3600 - 50 * 60, EAST);
        assert_eq!(today.heading(today.day_of(&summer)), "Today");
        let summer = check(summer.at - 3600, EAST);
        assert_eq!(today.heading(today.day_of(&summer)), "Yesterday");
        assert_eq!(today.time(&summer), "23:30");
    }

    #[test]
    fn a_check_ahead_of_the_clock_is_from_just_now() {
        let today = Today::new(NOW, 0);
        for at in [NOW + 60, NOW + 200_000, u64::MAX] {
            let check = check(at, 0);
            assert_eq!(today.heading(today.day_of(&check)), "Today");
            assert_eq!(today.time(&check), "Just now");
        }
    }

    #[test]
    fn dates_follow_the_calendar() {
        let of = |seconds: i64| calendar(seconds / DAY);
        assert_eq!(of(0), (1970, "Jan", 1));
        assert_eq!(of(951_782_400), (2000, "Feb", 29));
        assert_eq!(of(951_868_800), (2000, "Mar", 1));
        assert_eq!(of(1_798_675_200), (2026, "Dec", 31));
        assert_eq!(of(1_798_761_600), (2027, "Jan", 1));
        assert_eq!(calendar(i64::MAX), (LAST_YEAR, "Dec", 31));
        assert_eq!(calendar(-5), (1970, "Jan", 1));
    }

    #[test]
    fn the_tab_wakes_for_the_next_age_or_the_next_day_only() {
        let today = Today::new(NOW, EAST);
        let next = |checks: &[PastCheck]| today.next_tick(checks.iter());
        let midnight = NOW + 5 * 3600 + 40 * 60;
        let yesterday = check(NOW - 86_400, EAST);
        assert_eq!(next(&[]), None);
        assert_eq!(next(slice::from_ref(&yesterday)), Some(midnight));
        let recent = check(NOW - 90 * 60, EAST);
        assert_eq!(next(&[recent, yesterday]), Some(NOW + 30 * 60));
        let new = check(NOW, EAST);
        assert_eq!(next(&[new]), Some(NOW + 120), "no wakeup before it changes");
        let after = Today::new(midnight, EAST);
        assert_eq!(after.heading(after.day_of(&check(NOW, EAST))), "Yesterday");
    }
}
