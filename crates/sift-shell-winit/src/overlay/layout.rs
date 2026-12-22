//! Physical placement of overlay surfaces
//!
//! The Windows overlay host positions windows and click regions in
//! physical pixels, while surface specs and interactive regions are
//! logical. Conversions round outward, so a surface always covers its
//! logical rectangle and a region never loses a clickable pixel.
use sift_platform::coords::to_physical;
use sift_platform_api::{LogicalRect, PhysicalRect, Scale, SurfacePlacement, SurfaceRect};

/// The game's client area in physical pixels and the scale of its monitor
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameFrame {
    pub rect: PhysicalRect,
    pub scale: Scale,
}

/// Where a surface goes on screen, in physical pixels
///
/// Returns `None` when the offset or size does not fit.
#[must_use]
pub fn surface_bounds(placement: SurfacePlacement, game: GameFrame) -> Option<PhysicalRect> {
    match placement {
        SurfacePlacement::CoverGame => Some(game.rect),
        SurfacePlacement::GameRelative(rect) => {
            let offset = to_physical(rect, game.scale)?;
            Some(PhysicalRect {
                x: game.rect.x.checked_add(offset.x)?,
                y: game.rect.y.checked_add(offset.y)?,
                width: offset.width,
                height: offset.height,
            })
        }
    }
}

/// Interactive regions in window-relative physical pixels; rectangles that
/// do not fit are dropped
#[must_use]
pub fn physical_region(region: &[SurfaceRect], scale: Scale) -> Vec<PhysicalRect> {
    region
        .iter()
        .filter_map(|rect| {
            to_physical(
                LogicalRect {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                },
                scale,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(units: u32) -> Scale {
        Scale::try_from(units).unwrap()
    }

    const GAME: PhysicalRect = PhysicalRect {
        x: 1920,
        y: 0,
        width: 2560,
        height: 1440,
    };

    #[test]
    fn covering_surfaces_take_the_game_rectangle() {
        let frame = GameFrame {
            rect: GAME,
            scale: scale(150),
        };
        assert_eq!(
            surface_bounds(SurfacePlacement::CoverGame, frame),
            Some(GAME)
        );
    }

    #[test]
    fn game_relative_surfaces_scale_their_offset_and_size() {
        let frame = GameFrame {
            rect: GAME,
            scale: scale(180),
        };
        let panel = SurfacePlacement::GameRelative(LogicalRect {
            x: 10,
            y: 20,
            width: 301,
            height: 200,
        });
        assert_eq!(
            surface_bounds(panel, frame),
            Some(PhysicalRect {
                x: 1935,
                y: 30,
                width: 452,
                height: 300
            })
        );
    }

    #[test]
    fn regions_round_outward() {
        let region = [SurfaceRect {
            x: 1,
            y: 1,
            width: 3,
            height: 3,
        }];
        assert_eq!(
            physical_region(&region, scale(150)),
            [PhysicalRect {
                x: 1,
                y: 1,
                width: 4,
                height: 4
            }]
        );
    }
}
