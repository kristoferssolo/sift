//! How far to scroll to show something
use iced::Rectangle;

/// The offset that shows `target` in a scrollable whose visible part is
/// `view`, scrolled by `offset`: as near as possible, and the top of a
/// target taller than the view
///
/// `None` when the target is in view already. `target` is where the content
/// is laid out, before scrolling moves it.
#[must_use]
pub fn reveal_offset(view: Rectangle, offset: f32, target: Rectangle) -> Option<f32> {
    let top = target.y - view.y;
    let bottom = top + target.height - view.height;
    let shown = offset.max(bottom).min(top);
    ((shown - offset).abs() > f32::EPSILON).then_some(shown)
}

#[cfg(test)]
mod tests {
    use iced::{Point, Size};

    use super::*;

    /// The offset for a target `height` high at `top` of the content, in a
    /// view 300 high that is scrolled by 100
    fn offset(top: f32, height: f32) -> Option<f32> {
        let view = Rectangle::new(Point::new(12.0, 400.0), Size::new(500.0, 300.0));
        let target = Rectangle::new(Point::new(12.0, 400.0 + top), Size::new(500.0, height));
        reveal_offset(view, 100.0, target)
    }

    #[test]
    fn scrolls_only_as_far_as_needed() {
        assert_eq!(offset(150.0, 200.0), None, "in view");
        assert_eq!(offset(300.0, 200.0), Some(200.0), "below");
        assert_eq!(offset(47.0, 200.0), Some(47.0), "above");
        assert_eq!(offset(300.0, 400.0), Some(300.0), "too tall: its top");
    }
}
