//! Layout bounds as whole pixels

use iced::Rectangle;
use sift_platform_api::SurfaceRect;

use crate::regions::saturating_i32;

/// The smallest whole-pixel rectangle that contains `bounds` drawn `scale`
/// times as large, so rounding never shrinks a clickable area
pub(super) fn enclosing_rect(bounds: Rectangle, scale: f32) -> SurfaceRect {
    let left = saturating_i32((bounds.x * scale).floor());
    let top = saturating_i32((bounds.y * scale).floor());
    let right = saturating_i32(((bounds.x + bounds.width) * scale).ceil());
    let bottom = saturating_i32(((bounds.y + bounds.height) * scale).ceil());
    SurfaceRect {
        x: left,
        y: top,
        width: if right > left {
            right.abs_diff(left)
        } else {
            0
        },
        height: if bottom > top {
            bottom.abs_diff(top)
        } else {
            0
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_bounds_round_outward() {
        let rect = enclosing_rect(
            Rectangle {
                x: 1.5,
                y: -0.25,
                width: 2.0,
                height: 1.0,
            },
            1.0,
        );
        assert_eq!(
            rect,
            SurfaceRect {
                x: 1,
                y: -1,
                width: 3,
                height: 2,
            }
        );
    }

    #[test]
    fn a_larger_window_takes_clicks_where_it_is_drawn() {
        let bounds = Rectangle {
            x: 10.0,
            y: 20.0,
            width: 30.5,
            height: 40.0,
        };
        let expected = SurfaceRect {
            x: 12,
            y: 25,
            width: 39,
            height: 50,
        };
        assert_eq!(enclosing_rect(bounds, 1.25), expected);
    }

    #[test]
    fn non_finite_bounds_collapse_instead_of_panicking() {
        let rect = enclosing_rect(
            Rectangle {
                x: f32::NAN,
                y: 0.0,
                width: f32::INFINITY,
                height: -5.0,
            },
            1.0,
        );
        assert!(rect.is_empty());
    }
}
