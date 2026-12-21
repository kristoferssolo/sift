//! Conversions between logical, physical and per-output coordinate spaces
//!
//! Every conversion rounds outward: the start edge rounds down and the end
//! edge rounds up, so the result always covers the input. A game rectangle
//! converted either way never leaves an uncovered sliver, and an interactive
//! region never loses a fractional pixel. With an integer scale and aligned
//! input the conversion is exact. An empty span stays empty: only its
//! origin moves, rounded down.
mod output;
mod x11;

use sift_platform_api::{LogicalRect, PhysicalRect, Scale};

pub use crate::coords::{
    output::{OutputLayout, output_for_logical, output_for_physical},
    x11::{X11Rect, x11_to_logical},
};

/// Converts a logical rectangle to physical pixels at `scale`
///
/// Returns `None` when a component does not fit its type.
#[must_use]
pub fn to_physical(rect: LogicalRect, scale: Scale) -> Option<PhysicalRect> {
    let (x, width) = map_span(rect.x, rect.width, 0, 0, scale.units(), Scale::DENOMINATOR)?;
    let (y, height) = map_span(rect.y, rect.height, 0, 0, scale.units(), Scale::DENOMINATOR)?;
    Some(PhysicalRect {
        x,
        y,
        width,
        height,
    })
}

/// Converts a physical rectangle to logical pixels at `scale`
///
/// Returns `None` when a component does not fit its type.
#[must_use]
pub fn to_logical(rect: PhysicalRect, scale: Scale) -> Option<LogicalRect> {
    let (x, width) = map_span(rect.x, rect.width, 0, 0, Scale::DENOMINATOR, scale.units())?;
    let (y, height) = map_span(rect.y, rect.height, 0, 0, Scale::DENOMINATOR, scale.units())?;
    Some(LogicalRect {
        x,
        y,
        width,
        height,
    })
}

/// Maps the span `start..start + len` from a space whose origin is `from` to
/// one whose origin is `to`, scaling offsets by `num / den` and rounding
/// outward; an empty span stays empty
fn map_span(start: i32, len: u32, from: i32, to: i32, num: u32, den: u32) -> Option<(i32, u32)> {
    let num = i128::from(num);
    let den = i128::from(den);
    let offset = i128::from(start).checked_sub(i128::from(from))?;
    let end_offset = offset.checked_add(i128::from(len))?;
    let to = i128::from(to);
    let begin = floor_div(offset.checked_mul(num)?, den)?.checked_add(to)?;
    let end = match len {
        0 => begin,
        _ => ceil_div(end_offset.checked_mul(num)?, den)?.checked_add(to)?,
    };
    Some((
        i32::try_from(begin).ok()?,
        u32::try_from(end.checked_sub(begin)?).ok()?,
    ))
}

/// `n / d` rounded toward negative infinity, for positive `d`
const fn floor_div(n: i128, d: i128) -> Option<i128> {
    n.checked_div_euclid(d)
}

/// `n / d` rounded toward positive infinity, for positive `d`
fn ceil_div(n: i128, d: i128) -> Option<i128> {
    floor_div(n.checked_neg()?, d)?.checked_neg()
}

/// The middle of a span, rounded down
fn midpoint(start: i32, len: u32) -> i64 {
    // An i32 plus half a u32 always fits in an i64
    i64::from(start).saturating_add(i64::from(len / 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(units: u32) -> Scale {
        Scale::try_from(units).unwrap()
    }

    #[test]
    fn fractional_scale_rounds_outward_and_keeps_negative_origins() {
        let rect = LogicalRect {
            x: -3,
            y: 2,
            width: 10,
            height: 1,
        };
        // x: -4.5 rounds down to -5, the right edge 10.5 rounds up to 11
        assert_eq!(
            to_physical(rect, scale(180)),
            Some(PhysicalRect {
                x: -5,
                y: 3,
                width: 16,
                height: 2
            })
        );
    }

    #[test]
    fn out_of_range_components_are_rejected() {
        let rect = LogicalRect {
            x: i32::MIN,
            y: 0,
            width: 10,
            height: 10,
        };
        assert_eq!(to_physical(rect, scale(180)), None);
        let wide = LogicalRect {
            x: 0,
            width: u32::MAX,
            ..rect
        };
        assert_eq!(to_physical(wide, scale(180)), None);
    }

    #[test]
    fn a_1080p_panel_at_125_percent_is_exact() {
        let rect = LogicalRect {
            x: 1536,
            y: 0,
            width: 1536,
            height: 864,
        };
        assert_eq!(
            to_physical(rect, scale(150)),
            Some(PhysicalRect {
                x: 1920,
                y: 0,
                width: 1920,
                height: 1080
            })
        );
    }

    #[test]
    fn physical_to_logical_rounds_outward() {
        let rect = PhysicalRect {
            x: 1,
            y: 0,
            width: 2,
            height: 3,
        };
        // At 1.5: 0.67 rounds down to 0 and 2 stays 2
        assert_eq!(
            to_logical(rect, scale(180)),
            Some(LogicalRect {
                x: 0,
                y: 0,
                width: 2,
                height: 2
            })
        );
    }
}
