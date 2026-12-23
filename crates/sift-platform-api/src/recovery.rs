//! Bringing a window back that ended up off-screen
use std::cmp::Reverse;

use crate::geometry::LogicalRect;

/// `window` moved as little as possible to lie inside one of `areas`
///
/// `areas` are the places where the user can see it, such as the outputs or
/// the game's client area, in the same coordinates. The window goes to the
/// area that shows most of it, or else to the nearest one. In an area smaller
/// than the window its top left corner stays visible, which holds the grip
/// that drags it. Without areas it stays where it is.
///
/// A saved position goes through this whenever the window opens or `areas`
/// change, because the monitor or resolution it was saved on may be gone.
#[must_use]
pub fn keep_visible(window: LogicalRect, areas: &[LogicalRect]) -> LogicalRect {
    let rank = |area: &&LogicalRect| {
        let across = Span::x(window).against(Span::x(**area));
        let down = Span::y(window).against(Span::y(**area));
        let shown = across.shown.saturating_mul(down.shown);
        let away = across
            .away
            .saturating_pow(2)
            .saturating_add(down.away.saturating_pow(2));
        (Reverse(shown), away)
    };
    areas.iter().min_by_key(rank).map_or(window, |area| {
        let x = Span::x(window).start_within(Span::x(*area));
        let y = Span::y(window).start_within(Span::y(*area));
        LogicalRect { x, y, ..window }
    })
}

/// One side of a rectangle; 64 bits hold every sum of an `i32` and a `u32`
#[derive(Debug, Clone, Copy)]
struct Span {
    start: i64,
    length: i64,
}

/// How much of one span another shows, and the gap between them
struct Meeting {
    shown: i64,
    away: i64,
}

impl Span {
    fn new(start: i32, length: u32) -> Self {
        Self {
            start: start.into(),
            length: length.into(),
        }
    }

    fn x(rect: LogicalRect) -> Self {
        Self::new(rect.x, rect.width)
    }

    fn y(rect: LogicalRect) -> Self {
        Self::new(rect.y, rect.height)
    }

    const fn end(self) -> i64 {
        self.start.saturating_add(self.length)
    }

    fn against(self, area: Self) -> Meeting {
        let start = self.start.max(area.start);
        let common = self.end().min(area.end()).saturating_sub(start);
        Meeting {
            shown: common.max(0),
            away: common.min(0),
        }
    }

    /// The start nearest to this one's that fits the span into `area`
    fn start_within(self, area: Self) -> i32 {
        let last = area.end().saturating_sub(self.length);
        let start = self.start.min(last).max(area.start);
        // Between two `i32`s whenever it moved
        i32::try_from(start).unwrap_or(i32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, width: u32, height: u32) -> LogicalRect {
        LogicalRect {
            x,
            y,
            width,
            height,
        }
    }

    const MAIN: LogicalRect = rect(0, 0, 1920, 1080);
    const LEFT: LogicalRect = rect(-1280, 0, 1280, 1024);

    /// Where a 600 by 800 window at `x` and `y` goes
    fn corner(x: i32, y: i32, areas: &[LogicalRect]) -> (i32, i32) {
        let kept = keep_visible(rect(x, y, 600, 800), areas);
        assert_eq!((kept.width, kept.height), (600, 800));
        (kept.x, kept.y)
    }

    #[test]
    fn a_visible_window_stays() {
        for at in [(0, 0), (24, 24), (1320, 280), (-1280, 224), (-600, 0)] {
            assert_eq!(corner(at.0, at.1, &[MAIN, LEFT]), at);
        }
    }

    #[test]
    fn a_window_over_an_edge_moves_just_inside() {
        assert_eq!(corner(1900, 1000, &[MAIN]), (1320, 280));
        assert_eq!(corner(-10, -300, &[MAIN]), (0, 0));
        // Most of it is on the left output
        assert_eq!(corner(-500, 0, &[MAIN, LEFT]), (-600, 0));
        assert_eq!(corner(-100, 0, &[MAIN, LEFT]), (0, 0));
    }

    #[test]
    fn a_window_on_a_missing_monitor_goes_to_the_nearest_one() {
        assert_eq!(corner(2500, 100, &[LEFT, MAIN]), (1320, 100));
        assert_eq!(corner(-3000, 100, &[MAIN, LEFT]), (-1280, 100));
        assert_eq!(corner(i32::MIN, i32::MAX, &[MAIN]), (0, 280));
        assert_eq!(corner(i32::MAX, i32::MIN, &[MAIN]), (1320, 0));
    }

    #[test]
    fn a_window_larger_than_the_area_keeps_its_top_left_corner_visible() {
        let small = rect(100, 50, 400, 300);
        assert_eq!(corner(900, 900, &[small]), (100, 50));
    }

    #[test]
    fn without_areas_nothing_moves() {
        assert_eq!(corner(-5000, 7, &[]), (-5000, 7));
    }
}
