//! Toolkit-free value types that tokens are made of

/// An sRGB colour with straight 8-bit alpha
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Alpha as a fraction from 0 to 1
    #[must_use]
    pub fn alpha(self) -> f32 {
        f32::from(self.a) / 255.0
    }
}

/// A length in logical pixels
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Px(pub f32);

/// A length relative to the current font size
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Em(pub f32);

/// A percentage from 0 to 100
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Percent(pub f32);

/// A font weight from 100 to 900 in steps of 100, as in CSS
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FontWeight(pub u16);

/// Font families in fallback order; CSS generic families come last
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontStack(pub &'static [&'static str]);

/// A cubic Bézier easing curve from (0, 0) to (1, 1), as CSS `cubic-bezier`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    #[must_use]
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }
}

/// A drop shadow
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub x: Px,
    pub y: Px,
    pub blur: Px,
    pub color: Color,
}

impl Shadow {
    #[must_use]
    pub const fn new(x: Px, y: Px, blur: Px, color: Color) -> Self {
        Self { x, y, blur, color }
    }
}
