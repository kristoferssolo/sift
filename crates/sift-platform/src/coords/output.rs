//! Per-output conversions for multi-monitor layouts
use sift_platform_api::{LogicalRect, Output, OutputId, PhysicalRect, Scale};

use crate::coords::{map_span, midpoint, to_physical};

/// One output with its derived scale, ready for conversions
///
/// Logical and physical layouts can disagree about where an output sits: on
/// Windows the physical virtual screen places monitors by physical size, and
/// on Wayland the logical layout places them by logical size. Converting
/// through the output keeps both origins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputLayout {
    output: Output,
    scale: Scale,
}

impl OutputLayout {
    /// Derives the scale from the physical and logical widths, rounded to the
    /// nearest 120th, as electron-overlay-window's Wayland host does
    ///
    /// Returns `None` for an output with no width.
    #[must_use]
    pub fn new(output: Output) -> Option<Self> {
        let logical = u64::from(output.logical.width);
        let physical = u64::from(output.physical.width);
        let doubled = physical
            .checked_mul(u64::from(Scale::DENOMINATOR))?
            .checked_mul(2)?
            .checked_add(logical)?;
        let units = doubled.checked_div(logical.checked_mul(2)?)?;
        let scale = Scale::try_from(u32::try_from(units).ok()?).ok()?;
        Some(Self { output, scale })
    }

    /// An output whose physical origin and size follow from `logical` and
    /// `scale`
    #[must_use]
    pub fn from_logical(id: OutputId, logical: LogicalRect, scale: Scale) -> Option<Self> {
        let physical = to_physical(logical, scale)?;
        Some(Self {
            output: Output {
                id,
                logical,
                physical,
            },
            scale,
        })
    }

    #[must_use]
    pub const fn id(&self) -> OutputId {
        self.output.id
    }

    #[must_use]
    pub const fn scale(&self) -> Scale {
        self.scale
    }

    #[must_use]
    pub const fn logical(&self) -> LogicalRect {
        self.output.logical
    }

    #[must_use]
    pub const fn physical(&self) -> PhysicalRect {
        self.output.physical
    }

    /// Converts a global logical rectangle on this output to global physical
    /// pixels
    #[must_use]
    pub fn to_physical(&self, rect: LogicalRect) -> Option<PhysicalRect> {
        let (logical, physical, units) = (self.logical(), self.physical(), self.scale.units());
        let (x, width) = map_span(
            rect.x,
            rect.width,
            logical.x,
            physical.x,
            units,
            Scale::DENOMINATOR,
        )?;
        let (y, height) = map_span(
            rect.y,
            rect.height,
            logical.y,
            physical.y,
            units,
            Scale::DENOMINATOR,
        )?;
        Some(PhysicalRect {
            x,
            y,
            width,
            height,
        })
    }

    /// Converts a global physical rectangle on this output to global logical
    /// pixels
    #[must_use]
    pub fn to_logical(&self, rect: PhysicalRect) -> Option<LogicalRect> {
        let (logical, physical, units) = (self.logical(), self.physical(), self.scale.units());
        let (x, width) = map_span(
            rect.x,
            rect.width,
            physical.x,
            logical.x,
            Scale::DENOMINATOR,
            units,
        )?;
        let (y, height) = map_span(
            rect.y,
            rect.height,
            physical.y,
            logical.y,
            Scale::DENOMINATOR,
            units,
        )?;
        Some(LogicalRect {
            x,
            y,
            width,
            height,
        })
    }
}

/// The output holding a logical rectangle: the one containing its centre,
/// else the one it overlaps most
#[must_use]
pub fn output_for_logical(outputs: &[OutputLayout], rect: LogicalRect) -> Option<&OutputLayout> {
    let span = |r: LogicalRect| Span::new(r.x, r.y, r.width, r.height);
    pick(outputs, span(rect), |o| span(o.logical()))
}

/// The output holding a physical rectangle: the one containing its centre,
/// else the one it overlaps most
#[must_use]
pub fn output_for_physical(outputs: &[OutputLayout], rect: PhysicalRect) -> Option<&OutputLayout> {
    let span = |r: PhysicalRect| Span::new(r.x, r.y, r.width, r.height);
    pick(outputs, span(rect), |o| span(o.physical()))
}

fn pick(
    outputs: &[OutputLayout],
    rect: Span,
    bounds: impl Fn(&OutputLayout) -> Span,
) -> Option<&OutputLayout> {
    let (cx, cy) = rect.centre();
    outputs
        .iter()
        .find(|o| bounds(o).contains(cx, cy))
        .or_else(|| {
            outputs
                .iter()
                .map(|o| (bounds(o).overlap(&rect), o))
                .filter(|(area, _)| *area > 0)
                .max_by_key(|(area, _)| *area)
                .map(|(_, o)| o)
        })
}

/// A half-open rectangle in i64, so edges never overflow
#[derive(Clone, Copy)]
struct Span {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
    centre: (i64, i64),
}

impl Span {
    fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        // An i32 plus a u32 always fits in an i64
        let right = i64::from(x).saturating_add(i64::from(width));
        let bottom = i64::from(y).saturating_add(i64::from(height));
        Self {
            left: x.into(),
            top: y.into(),
            right,
            bottom,
            centre: (midpoint(x, width), midpoint(y, height)),
        }
    }

    const fn centre(&self) -> (i64, i64) {
        self.centre
    }

    const fn contains(&self, x: i64, y: i64) -> bool {
        self.left <= x && x < self.right && self.top <= y && y < self.bottom
    }

    fn overlap(&self, other: &Self) -> i64 {
        let width = self
            .right
            .min(other.right)
            .saturating_sub(self.left.max(other.left));
        let height = self
            .bottom
            .min(other.bottom)
            .saturating_sub(self.top.max(other.top));
        width.max(0).saturating_mul(height.max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: u32, logical: (i32, i32, u32, u32), physical: (i32, i32, u32, u32)) -> Output {
        Output {
            id: OutputId(id),
            logical: LogicalRect {
                x: logical.0,
                y: logical.1,
                width: logical.2,
                height: logical.3,
            },
            physical: PhysicalRect {
                x: physical.0,
                y: physical.1,
                width: physical.2,
                height: physical.3,
            },
        }
    }

    /// A 1080p monitor at 100% left of a 4K monitor at 150%, in Wayland's
    /// logical layout and Windows' physical layout
    fn desk() -> Vec<OutputLayout> {
        [
            output(1, (0, 0, 1920, 1080), (0, 0, 1920, 1080)),
            output(2, (1920, 0, 2560, 1440), (1920, 0, 3840, 2160)),
        ]
        .into_iter()
        .filter_map(OutputLayout::new)
        .collect()
    }

    #[test]
    fn scale_comes_from_the_mode_and_logical_widths() {
        let scales: Vec<_> = desk().iter().map(|o| o.scale().units()).collect();
        assert_eq!(scales, [120, 180]);
        let odd = output(3, (0, 0, 1707, 960), (0, 0, 2560, 1440));
        assert_eq!(OutputLayout::new(odd).map(|o| o.scale().units()), Some(180));
        assert_eq!(
            OutputLayout::new(output(4, (0, 0, 0, 0), (0, 0, 10, 10))),
            None
        );
    }

    #[test]
    fn conversions_keep_each_outputs_own_origin() {
        let desk = desk();
        let second = &desk[1];
        let game = LogicalRect {
            x: 1920 + 100,
            y: 40,
            width: 1600,
            height: 900,
        };
        let physical = second.to_physical(game).unwrap();
        assert_eq!(
            physical,
            PhysicalRect {
                x: 1920 + 150,
                y: 60,
                width: 2400,
                height: 1350
            }
        );
        assert_eq!(second.to_logical(physical), Some(game));
    }

    #[test]
    fn the_centre_picks_the_output_and_overlap_breaks_gaps() {
        let desk = desk();
        let straddling = LogicalRect {
            x: 1800,
            y: 0,
            width: 400,
            height: 300,
        };
        assert_eq!(
            output_for_logical(&desk, straddling).map(OutputLayout::id),
            Some(OutputId(2))
        );
        let below = LogicalRect {
            x: 1700,
            y: 1000,
            width: 400,
            height: 300,
        };
        // Centre (1900, 1150) is in neither; it overlaps the second more
        assert_eq!(
            output_for_logical(&desk, below).map(OutputLayout::id),
            Some(OutputId(2))
        );
        let nowhere = LogicalRect {
            x: -5000,
            y: -5000,
            width: 10,
            height: 10,
        };
        assert_eq!(output_for_logical(&desk, nowhere), None);
        let physical = PhysicalRect {
            x: 2000,
            y: 0,
            width: 3000,
            height: 1600,
        };
        assert_eq!(
            output_for_physical(&desk, physical).map(OutputLayout::id),
            Some(OutputId(2))
        );
    }
}
