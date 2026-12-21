//! Layer 0 portable geometry for platform events
use std::num::NonZeroU32;

/// Positive scale in 120ths, so 150% is 180
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale(pub NonZeroU32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl TryFrom<u32> for Scale {
    type Error = std::num::TryFromIntError;
    fn try_from(units: u32) -> Result<Self, Self::Error> {
        NonZeroU32::try_from(units).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_is_not_a_scale() {
        assert!(Scale::try_from(0).is_err());
    }
}
