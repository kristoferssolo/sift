//! Layer 5 platform facade and regular-window fallback
use sift_platform_api::{LogicalRect, PhysicalRect, Scale};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Window,
}

pub const REGULAR_WINDOW: &[Capability] = &[Capability::Window];

/// Truncates fractional pixels toward zero and rejects out-of-range components
#[must_use]
pub fn to_physical(rect: LogicalRect, scale: Scale) -> Option<PhysicalRect> {
    let pixels = |n: i128| n.checked_mul(i128::from(scale.0.get()))?.checked_div(120);
    Some(PhysicalRect {
        x: pixels(rect.x.into())?.try_into().ok()?,
        y: pixels(rect.y.into())?.try_into().ok()?,
        width: pixels(rect.width.into())?.try_into().ok()?,
        height: pixels(rect.height.into())?.try_into().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_scale_preserves_negative_origins_and_checks_overflow() {
        let scale = Scale::try_from(180).unwrap();
        let rect = LogicalRect {
            x: -3,
            y: 2,
            width: 10,
            height: 1,
        };
        assert_eq!(
            to_physical(rect, scale),
            Some(PhysicalRect {
                x: -4,
                y: 3,
                width: 15,
                height: 1
            })
        );
        assert_eq!(
            to_physical(
                LogicalRect {
                    x: i32::MIN,
                    ..rect
                },
                scale
            ),
            None
        );
        assert_eq!(
            to_physical(
                LogicalRect {
                    width: u32::MAX,
                    ..rect
                },
                scale
            ),
            None
        );
    }
}
