//! Portable geometry: scales, logical and physical rectangles, outputs and placement
use std::num::{NonZeroU32, TryFromIntError};

/// Positive scale in 120ths, so 150% is 180
///
/// 120ths match the Wayland fractional-scale protocol and represent every
/// Windows DPI step (96 DPI is 120, 120 DPI is 150, 144 DPI is 180) exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Scale(pub NonZeroU32);

impl Scale {
    /// The denominator of every scale
    pub const DENOMINATOR: u32 = 120;
    /// 100%: one physical pixel per logical pixel
    pub const IDENTITY: Self = Self(NonZeroU32::MIN.saturating_add(Self::DENOMINATOR - 1));

    /// The scale in 120ths
    #[must_use]
    pub const fn units(self) -> u32 {
        self.0.get()
    }
}

impl TryFrom<u32> for Scale {
    type Error = TryFromIntError;
    fn try_from(units: u32) -> Result<Self, Self::Error> {
        NonZeroU32::try_from(units).map(Self)
    }
}

/// A rectangle in logical pixels, in the global layout of the desktop
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A rectangle in physical pixels, in the global layout of the desktop
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Opaque id of one monitor; backends map it to their native output object
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutputId(pub u32);

/// One monitor: where it sits in logical and in physical space
///
/// The scale is derived from the two sizes, so a backend reports what it
/// measured instead of a rounded factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Output {
    pub id: OutputId,
    pub logical: LogicalRect,
    pub physical: PhysicalRect,
}

/// Where the game window is, as precisely as the backend knows
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placement {
    /// The client area of the game in global logical pixels, and the output
    /// that holds it when the backend knows
    Exact {
        rect: LogicalRect,
        output: Option<OutputId>,
    },
    /// Only the output is known, as with Wayland foreign-toplevel tracking;
    /// exact for fullscreen and borderless games
    OutputOnly(OutputId),
    /// The backend knows the window exists but not where
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_not_a_scale() {
        assert!(Scale::try_from(0).is_err());
    }

    #[test]
    fn identity_is_one_denominator() {
        assert_eq!(Scale::IDENTITY.units(), Scale::DENOMINATOR);
    }
}
