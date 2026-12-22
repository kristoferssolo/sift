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
use sift_widgets::widget::reveal_offset;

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
        reveal_offset(view, translation.y, self.open?)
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
