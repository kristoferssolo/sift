//! Scrolls the open row of a tab's list into view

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

/// The scrollable around the rows of the tab that shows
pub(super) const LIST: Id = Id::new("list");

/// The open row in it
pub(super) const OPEN_ROW: Id = Id::new("open-row");

/// A task that scrolls the list by as little as shows the open row, or its
/// top if it is taller than the list; it sends no message
pub fn reveal<Message: Send + 'static>() -> Task<Message> {
    operate(Reveal::default())
}

/// Finds the list and the open row, then scrolls in a second pass
#[derive(Debug, Default)]
struct Reveal {
    /// The visible part of the list and how far it is scrolled
    list: Option<(Rectangle, Vector)>,
    open: Option<Rectangle>,
}

impl Reveal {
    /// The offset to scroll to, if the open row is not in view
    fn offset(&self) -> Option<f32> {
        let (view, translation) = self.list?;
        reveal_offset(view, translation.y, self.open?)
    }
}

impl<T: Send + 'static> Operation<T> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&OPEN_ROW) {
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
        if id == Some(&LIST) {
            self.list = Some((bounds, translation));
        }
    }

    fn finish(&self) -> Outcome<T> {
        self.offset().map_or(Outcome::None, |y| {
            let offset = AbsoluteOffset {
                x: None,
                y: Some(y),
            };
            Outcome::Chain(Box::new(scroll_to(LIST, offset)))
        })
    }
}
