//! Xwayland game bounds to the logical layout
//!
//! Ported from `x11BoundsToLogical` in `src/wayland/tracker.ts` of
//! electron-overlay-window, MIT licensed, Copyright (c) 2020 Alexander
//! Drozdov. The Wayland tracker comes from the layer-shell pull request
//! (scalpelpoe/electron-overlay-window#14), read at commit
//! `d4b817f246667888d89e26ed86695aa29ececf75` of
//! <https://github.com/kristoferssolo/electron-overlay-window>. See
//! `THIRD-PARTY-NOTICES.md`.
use sift_platform_api::{LogicalRect, Placement, Scale};

use crate::coords::{OutputLayout, output_for_logical};

/// A window rectangle in the X11 root window's coordinates
///
/// Under Xwayland these are logical pixels, unless the compositor lets X11
/// clients render at native resolution (`KWin`'s "apply scaling themselves",
/// Hyprland's `force_zero_scaling`), where they are physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X11Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Places X11 bounds in the logical layout
///
/// A fullscreen game covers one output exactly, in logical or in physical
/// pixels, which identifies the output whichever space the compositor uses.
/// Physical matches try the output's reported physical rectangle, then its
/// logical origin scaled, as the original does. The X11 root origin can
/// differ from both, so a match by size alone is the last resort. Other
/// bounds are taken as logical.
#[must_use]
pub fn x11_to_logical(bounds: X11Rect, outputs: &[OutputLayout]) -> Placement {
    let covering = outputs
        .iter()
        .find(|o| covers(bounds, o, false, true))
        .or_else(|| outputs.iter().find(|o| is_physical_rect(bounds, o)))
        .or_else(|| outputs.iter().find(|o| covers(bounds, o, true, true)))
        .or_else(|| {
            outputs
                .iter()
                .find(|o| covers(bounds, o, false, false) || covers(bounds, o, true, false))
        });
    if let Some(output) = covering {
        return Placement::Exact {
            rect: output.logical(),
            output: Some(output.id()),
        };
    }
    let rect = LogicalRect {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
    };
    Placement::Exact {
        rect,
        output: output_for_logical(outputs, rect).map(OutputLayout::id),
    }
}

/// Whether `bounds` is the output's reported physical rectangle within a
/// pixel
fn is_physical_rect(bounds: X11Rect, output: &OutputLayout) -> bool {
    let physical = output.physical();
    near(bounds.x.into(), physical.x.into())
        && near(bounds.y.into(), physical.y.into())
        && near(bounds.width.into(), physical.width.into())
        && near(bounds.height.into(), physical.height.into())
}

/// Whether `bounds` covers `output` within a pixel, with the output measured
/// in logical pixels or scaled to physical ones
fn covers(bounds: X11Rect, output: &OutputLayout, scaled: bool, with_position: bool) -> bool {
    let units = if scaled {
        output.scale().units()
    } else {
        Scale::DENOMINATOR
    };
    let logical = output.logical();
    let size = near(bounds.width.into(), scaled_len(logical.width.into(), units))
        && near(
            bounds.height.into(),
            scaled_len(logical.height.into(), units),
        );
    let position = !with_position
        || (near(bounds.x.into(), scaled_len(logical.x.into(), units))
            && near(bounds.y.into(), scaled_len(logical.y.into(), units)));
    size && position
}

/// `value * units / 120`, rounded to the nearest pixel
fn scaled_len(value: i64, units: u32) -> i64 {
    // |value| < 2^33 and units < 2^32, so the product fits an i64 with room
    let doubled = value
        .saturating_mul(i64::from(units))
        .saturating_mul(2)
        .saturating_add(i64::from(Scale::DENOMINATOR));
    doubled
        .checked_div_euclid(TWICE_DENOMINATOR)
        .unwrap_or(value)
}

const TWICE_DENOMINATOR: i64 = 240;

const fn near(a: i64, b: i64) -> bool {
    a.abs_diff(b) <= 1
}

#[cfg(test)]
mod tests {
    use sift_platform_api::{Output, OutputId, PhysicalRect};

    use super::*;

    /// A 4K monitor at 150% right of a 1080p monitor at 100%
    fn outputs() -> Vec<OutputLayout> {
        let layout = |id, x, width, height, units| {
            OutputLayout::from_logical(
                OutputId(id),
                LogicalRect {
                    x,
                    y: 0,
                    width,
                    height,
                },
                Scale::try_from(units).unwrap(),
            )
            .unwrap()
        };
        vec![
            layout(1, 0, 1920, 1080, 120),
            layout(2, 1920, 2560, 1440, 180),
        ]
    }

    fn exact(x: i32, width: u32, height: u32, output: u32) -> Placement {
        Placement::Exact {
            rect: LogicalRect {
                x,
                y: 0,
                width,
                height,
            },
            output: Some(OutputId(output)),
        }
    }

    #[test]
    fn a_fullscreen_window_in_logical_pixels_maps_to_its_output() {
        let bounds = X11Rect {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
        };
        assert_eq!(
            x11_to_logical(bounds, &outputs()),
            exact(1920, 2560, 1440, 2)
        );
    }

    #[test]
    fn a_fullscreen_window_in_physical_pixels_maps_to_its_output() {
        let bounds = X11Rect {
            x: 2880,
            y: 0,
            width: 3840,
            height: 2160,
        };
        assert_eq!(
            x11_to_logical(bounds, &outputs()),
            exact(1920, 2560, 1440, 2)
        );
    }

    #[test]
    fn a_size_match_wins_when_the_root_origin_differs() {
        let bounds = X11Rect {
            x: 1920,
            y: 0,
            width: 3840,
            height: 2160,
        };
        assert_eq!(
            x11_to_logical(bounds, &outputs()),
            exact(1920, 2560, 1440, 2)
        );
    }

    #[test]
    fn equal_panels_at_mixed_scales_match_by_physical_rect() {
        // Two 1080p panels side by side; the right one runs at 150%
        let panel = |id, x, width, height, units| {
            OutputLayout::new(Output {
                id: OutputId(id),
                logical: LogicalRect {
                    x,
                    y: 0,
                    width,
                    height,
                },
                physical: PhysicalRect {
                    x,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
            })
            .filter(|layout| layout.scale().units() == units)
            .unwrap()
        };
        let outputs = [panel(1, 0, 1920, 1080, 120), panel(2, 1920, 1280, 720, 180)];
        let bounds = X11Rect {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(x11_to_logical(bounds, &outputs), exact(1920, 1280, 720, 2));
    }

    #[test]
    fn windowed_bounds_stay_logical() {
        let bounds = X11Rect {
            x: 100,
            y: 0,
            width: 1280,
            height: 720,
        };
        assert_eq!(x11_to_logical(bounds, &outputs()), exact(100, 1280, 720, 1));
    }
}
