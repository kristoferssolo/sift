//! Monitors, DPI and the logical rectangles platform events carry
//!
//! Sift runs `PerMonitorV2` DPI aware, so Win32 reports physical pixels.
//! Windows has no global logical layout, so each monitor keeps its physical
//! origin as its logical origin and divides its size by its scale; a window
//! converts through the monitor that holds it. `sift-platform`'s
//! `OutputLayout` maps back the same way. Every conversion rounds outward,
//! so a converted game rectangle always covers the original.
use sift_platform_api::{LogicalRect, Output, OutputId, PhysicalRect, Scale};

/// The DPI of a 100% monitor
pub const BASE_DPI: u32 = 96;

/// One monitor as Win32 reports it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Monitor {
    pub id: OutputId,
    /// The whole monitor in physical virtual-screen pixels
    pub physical: PhysicalRect,
    /// The effective DPI, 96 at 100%
    pub dpi: u32,
}

impl Monitor {
    /// The monitor's scale in 120ths, rounded to the nearest unit
    ///
    /// Returns `None` for a zero DPI.
    #[must_use]
    pub fn scale(&self) -> Option<Scale> {
        let units = div_round(
            u64::from(self.dpi).checked_mul(u64::from(Scale::DENOMINATOR))?,
            u64::from(BASE_DPI),
        )?;
        Scale::try_from(u32::try_from(units).ok()?).ok()
    }

    /// The monitor as a platform [`Output`]
    #[must_use]
    pub fn output(&self) -> Option<Output> {
        let dpi = u64::from(self.dpi);
        let base = u64::from(BASE_DPI);
        let size = |physical: u32| -> Option<u32> {
            u32::try_from(div_round(u64::from(physical).checked_mul(base)?, dpi)?).ok()
        };
        Some(Output {
            id: self.id,
            logical: LogicalRect {
                x: self.physical.x,
                y: self.physical.y,
                width: size(self.physical.width)?,
                height: size(self.physical.height)?,
            },
            physical: self.physical,
        })
    }

    /// Converts a physical rectangle on this monitor to logical pixels
    #[must_use]
    pub fn to_logical(&self, rect: PhysicalRect) -> Option<LogicalRect> {
        let (x, width) = span(rect.x, rect.width, self.physical.x, BASE_DPI, self.dpi)?;
        let (y, height) = span(rect.y, rect.height, self.physical.y, BASE_DPI, self.dpi)?;
        Some(LogicalRect {
            x,
            y,
            width,
            height,
        })
    }

    /// Converts a logical rectangle on this monitor to physical pixels
    #[must_use]
    pub fn to_physical(&self, rect: LogicalRect) -> Option<PhysicalRect> {
        let (x, width) = span(rect.x, rect.width, self.physical.x, self.dpi, BASE_DPI)?;
        let (y, height) = span(rect.y, rect.height, self.physical.y, self.dpi, BASE_DPI)?;
        Some(PhysicalRect {
            x,
            y,
            width,
            height,
        })
    }

    /// Whether `rect` covers this whole monitor, which is how a borderless
    /// or exclusive fullscreen game looks
    #[must_use]
    pub fn is_covered_by(&self, rect: PhysicalRect) -> bool {
        rect == self.physical
    }
}

/// Maps `start..start + len` around `origin`, scaling the offsets by
/// `num / den` and rounding outward
fn span(start: i32, len: u32, origin: i32, num: u32, den: u32) -> Option<(i32, u32)> {
    let (num, den) = (i64::from(num), i64::from(den));
    let offset = i64::from(start).checked_sub(i64::from(origin))?;
    let end = offset.checked_add(i64::from(len))?;
    let begin = offset.checked_mul(num)?.checked_div_euclid(den)?;
    let finish = if len == 0 {
        begin
    } else {
        ceil_div(end.checked_mul(num)?, den)?
    };
    let x = i32::try_from(begin.checked_add(i64::from(origin))?).ok()?;
    let width = u32::try_from(finish.checked_sub(begin)?).ok()?;
    Some((x, width))
}

fn ceil_div(value: i64, den: i64) -> Option<i64> {
    let floor = value.checked_div_euclid(den)?;
    if value.checked_rem_euclid(den)? == 0 {
        Some(floor)
    } else {
        floor.checked_add(1)
    }
}

fn div_round(value: u64, den: u64) -> Option<u64> {
    value.checked_add(den.checked_div(2)?)?.checked_div(den)
}

/// Gives each native monitor handle a stable [`OutputId`] for the life of
/// the tracker
#[derive(Debug, Clone, Default)]
pub struct OutputIds {
    known: Vec<usize>,
}

impl OutputIds {
    /// The id of `handle`, assigning the next one on first sight
    pub fn id(&mut self, handle: usize) -> OutputId {
        let index = self
            .known
            .iter()
            .position(|known| *known == handle)
            .unwrap_or_else(|| {
                self.known.push(handle);
                self.known.len().saturating_sub(1)
            });
        OutputId(u32::try_from(index).unwrap_or(u32::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn monitor(x: i32, width: u32, height: u32, dpi: u32) -> Monitor {
        Monitor {
            id: OutputId(0),
            physical: PhysicalRect {
                x,
                y: 0,
                width,
                height,
            },
            dpi,
        }
    }

    #[test]
    fn dpi_steps_map_to_exact_scales() {
        for (dpi, units) in [(96, 120), (120, 150), (144, 180), (168, 210), (192, 240)] {
            assert_eq!(monitor(0, 1, 1, dpi).scale().map(Scale::units), Some(units));
        }
        assert_eq!(monitor(0, 1, 1, 0).scale(), None);
    }

    #[test]
    fn outputs_keep_the_physical_origin_and_divide_the_size() {
        let output = monitor(2560, 3840, 2160, 192).output().unwrap();
        assert_eq!(
            output.logical,
            LogicalRect {
                x: 2560,
                y: 0,
                width: 1920,
                height: 1080
            }
        );
        let fractional = monitor(0, 2560, 1440, 144).output().unwrap();
        assert_eq!(fractional.logical.width, 1707);
    }

    #[test]
    fn window_rectangles_convert_through_their_monitor_and_round_outward() {
        let screen = monitor(1920, 2880, 1620, 144);
        let window = PhysicalRect {
            x: 1921,
            y: 3,
            width: 1001,
            height: 600,
        };
        let logical = screen.to_logical(window).unwrap();
        assert_eq!(
            logical,
            LogicalRect {
                x: 1920,
                y: 2,
                width: 668,
                height: 400
            }
        );
        let back = screen.to_physical(logical).unwrap();
        assert!(back.x <= window.x && back.width >= window.width);
    }

    #[test]
    fn integer_scales_round_trip_exactly() {
        let screen = monitor(-3840, 3840, 2160, 192);
        let window = PhysicalRect {
            x: -3000,
            y: 100,
            width: 1600,
            height: 900,
        };
        let logical = screen.to_logical(window).unwrap();
        assert_eq!(screen.to_physical(logical), Some(window));
    }

    #[test]
    fn output_ids_are_stable_per_handle() {
        let mut ids = OutputIds::default();
        assert_eq!(ids.id(0x10), OutputId(0));
        assert_eq!(ids.id(0x20), OutputId(1));
        assert_eq!(ids.id(0x10), OutputId(0));
    }
}
