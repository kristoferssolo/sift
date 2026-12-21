//! Surfaces the UI declares and the shell presents
//!
//! `sift-ui` describes every surface it wants as a [`SurfaceSpec`]; a shell
//! diffs consecutive lists and applies only the changes with its platform
//! mechanism. Interactive regions are [`SurfaceRect`]s the UI reports per
//! surface; everything outside them passes clicks through.
use crate::geometry::LogicalRect;

/// App-chosen id of one surface, stable for the surface's lifetime
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurfaceId(pub u32);

/// What a surface is for, which decides how a shell creates it
///
/// A role never changes in place: a shell recreates a surface whose role
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceRole {
    /// The canvas covering the game, holding panels laid out inside it
    Overlay,
    /// A separate surface for one panel, where per-panel hit testing is
    /// cheaper than regions on the overlay
    Panel,
}

/// Where a surface sits
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfacePlacement {
    /// Covers the game's client area, or its output when only the output is
    /// known
    CoverGame,
    /// A rectangle in logical pixels relative to the top-left corner of the
    /// game's client area
    GameRelative(LogicalRect),
}

/// How a surface takes pointer input
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputMode {
    /// Every click passes through to the window below
    Passive,
    /// Only the interactive regions the UI reports take clicks
    Regions,
    /// The whole surface takes clicks
    Interactive,
}

/// When a surface takes keyboard focus
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyboardMode {
    /// Never
    None,
    /// After an explicit interaction, released back to the game on dismissal
    OnDemand,
    /// Holds keyboard focus while visible
    Exclusive,
}

/// One surface the UI wants, as plain data
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SurfaceSpec {
    pub id: SurfaceId,
    pub role: SurfaceRole,
    pub placement: SurfacePlacement,
    pub input: InputMode,
    pub keyboard: KeyboardMode,
    /// A hidden surface keeps its rendering resources; only removing its spec
    /// destroys it
    pub visible: bool,
}

/// A rectangle in logical pixels relative to a surface's top-left corner
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurfaceRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl SurfaceRect {
    /// Whether the rectangle covers no area
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}
