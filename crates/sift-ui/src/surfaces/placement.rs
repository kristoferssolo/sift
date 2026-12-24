//! Where each game's window is and how large it shows

use iced::Point;
use sift_core::settings::{GamePreferences, OverlaySize, Position};

use crate::regions::saturating_i32;

/// The window's place on its surface and its size
///
/// The place is in the surface's logical pixels at their normal size, so it
/// stays the same when the user changes the size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Placement {
    /// `None` until the user moves the window
    position: Option<Position>,
    size: OverlaySize,
}

impl Placement {
    /// How much larger the content is drawn than it is laid out
    pub(super) fn scale(self) -> f32 {
        f32::from(self.size.percent()) / 100.0
    }

    /// The window's corner in the lengths of its layout, `margin` away from
    /// the surface's own until the user moves it
    pub(super) fn corner(self, margin: f32) -> Point {
        let corner = self.position.map_or_else(
            || Point::new(margin, margin),
            |at| Point::new(coordinate(at.x), coordinate(at.y)),
        );
        Point::new(corner.x / self.scale(), corner.y / self.scale())
    }

    /// The user dragged the corner to `corner` in the layout
    pub(super) fn move_to(&mut self, corner: Point) -> Position {
        let axis = |at: f32| saturating_i32((at * self.scale()).round());
        let position = Position {
            x: axis(corner.x),
            y: axis(corner.y),
        };
        self.position = Some(position);
        position
    }

    /// Take the size of `chosen`, and the position unless the user moved the
    /// window already
    pub(super) fn follow(&mut self, chosen: &GamePreferences) {
        self.size = chosen.size;
        self.position = self.position.or(chosen.position);
    }
}

/// Coordinates beyond any display clamp to the `i16` range, which `f32`
/// holds exactly
fn coordinate(value: i32) -> f32 {
    let clamped = value.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
    i16::try_from(clamped).map_or(0.0, f32::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: f32 = 24.0;

    fn chosen(size: u16, position: Option<Position>) -> GamePreferences {
        GamePreferences {
            size: size.into(),
            position,
            ..GamePreferences::default()
        }
    }

    #[test]
    fn a_new_size_keeps_the_corner_in_place() {
        let mut placement = Placement::default();
        assert_eq!(placement.corner(MARGIN), Point::new(24.0, 24.0));
        placement.follow(&chosen(150, None));
        assert_eq!(placement.corner(MARGIN), Point::new(16.0, 16.0));

        let position = Position { x: 300, y: 150 };
        placement.follow(&chosen(100, Some(position)));
        assert_eq!(placement.corner(MARGIN), Point::new(300.0, 150.0));
        placement.follow(&chosen(150, Some(position)));
        assert_eq!(placement.corner(MARGIN), Point::new(200.0, 100.0));
        let moved = placement.move_to(Point::new(20.2, 40.0));
        assert_eq!(moved, Position { x: 30, y: 60 });
    }

    #[test]
    fn a_drag_wins_over_the_place_that_is_still_saved() {
        let mut placement = Placement::default();
        let dragged = placement.move_to(Point::new(5.0, 6.0));
        placement.follow(&chosen(100, Some(Position { x: 90, y: 90 })));
        assert_eq!(placement.position, Some(dragged));
    }
}
