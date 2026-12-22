//! Scrolls an opened listing into view

use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{
            Outcome, Scrollable,
            scrollable::{AbsoluteOffset, scroll_to},
        },
    },
};

/// The scrollable around the listings
pub(super) const LISTINGS: Id = Id::new("listings");

/// The open listing with its full item
pub(super) const OPEN_LISTING: Id = Id::new("open-listing");

/// A task that scrolls the listings by as little as shows the open one, or
/// its top if it is taller than they are; it sends no message
pub fn reveal<Message: Send + 'static>() -> Task<Message> {
    operate(Reveal::default())
}

/// Finds the listings and the open one, then scrolls in a second pass
#[derive(Debug, Default)]
struct Reveal {
    /// The visible part of the listings and how far they are scrolled
    listings: Option<(Rectangle, Vector)>,
    open: Option<Rectangle>,
}

impl Reveal {
    /// The offset to scroll to, if the open listing is not in view
    fn offset(&self) -> Option<f32> {
        let (view, translation) = self.listings?;
        let open = self.open?;
        let top = open.y - view.y;
        let bottom = top + open.height - view.height;
        let offset = translation.y.max(bottom).min(top);
        ((offset - translation.y).abs() > f32::EPSILON).then_some(offset)
    }
}

impl<T: Send + 'static> Operation<T> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&OPEN_LISTING) {
            self.open = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&LISTINGS) {
            self.listings = Some((bounds, translation));
        }
    }

    fn finish(&self) -> Outcome<T> {
        self.offset().map_or(Outcome::None, |y| {
            let offset = AbsoluteOffset {
                x: None,
                y: Some(y),
            };
            Outcome::Chain(Box::new(scroll_to(LISTINGS, offset)))
        })
    }
}

#[cfg(test)]
mod tests {
    use iced::{Point, Size};

    use super::*;

    /// The offset for an open listing `height` high at `top` of the content,
    /// in a view 300 high that is scrolled by 100
    fn offset(top: f32, height: f32) -> Option<f32> {
        let view = Rectangle::new(Point::new(12.0, 400.0), Size::new(500.0, 300.0));
        let open = Rectangle::new(Point::new(12.0, 400.0 + top), Size::new(500.0, height));
        Reveal {
            listings: Some((view, Vector::new(0.0, 100.0))),
            open: Some(open),
        }
        .offset()
    }

    #[test]
    fn scrolls_only_as_far_as_needed() {
        assert_eq!(offset(150.0, 200.0), None, "in view");
        assert_eq!(offset(300.0, 200.0), Some(200.0), "below");
        assert_eq!(offset(47.0, 200.0), Some(47.0), "above");
        assert_eq!(offset(300.0, 400.0), Some(300.0), "too tall: its top");
    }
}
