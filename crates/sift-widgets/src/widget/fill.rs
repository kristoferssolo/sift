//! A column whose last part fills the height that is left
use iced::{
    Element, Event, Length, Point, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};

/// `top` at its own height, then `rest` down to `height`
///
/// `rest` never gets less than `min_rest`; the column then grows past
/// `height`, for a scrollable around it to handle. An ordinary column cannot
/// do this inside a scrollable, where nothing may fill the height.
pub struct Fill<'a, Message, Theme, Renderer> {
    parts: [Element<'a, Message, Theme, Renderer>; 2],
    height: f32,
    min_rest: f32,
}

impl<'a, Message, Theme, Renderer> Fill<'a, Message, Theme, Renderer> {
    #[must_use]
    pub fn new(
        top: impl Into<Element<'a, Message, Theme, Renderer>>,
        rest: impl Into<Element<'a, Message, Theme, Renderer>>,
        height: f32,
        min_rest: f32,
    ) -> Self {
        Self {
            parts: [top.into(), rest.into()],
            height,
            min_rest,
        }
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Fill<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let width = limits.max().width;
        let [top, rest] = &mut self.parts;
        let [top_tree, rest_tree] = tree.children.as_mut_slice() else {
            return Node::new(Size::ZERO);
        };
        let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let top = top.as_widget_mut().layout(top_tree, renderer, &limits);
        let top_height = top.size().height;
        let left = self.height - top_height;
        // Adding the parts up again could round past `height`
        let (left, height) = if left >= self.min_rest {
            (left, self.height)
        } else {
            (self.min_rest, top_height + self.min_rest)
        };
        let limits = Limits::new(Size::ZERO, Size::new(width, left));
        let rest = rest
            .as_widget_mut()
            .layout(rest_tree, renderer, &limits)
            .move_to(Point::new(0.0, top_height));
        Node::with_children(Size::new(width, height), vec![top, rest])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((part, tree), layout) in self
                .parts
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                part.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((part, tree), layout) in self
            .parts
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.parts
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((part, tree), layout)| {
                part.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((part, tree), layout) in self
            .parts
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .filter(|(_, layout)| layout.bounds().intersects(viewport))
        {
            part.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Fill<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(fill: Fill<'a, Message, Theme, Renderer>) -> Self {
        Self::new(fill)
    }
}

// iced's null renderer `()` exists only in debug builds
#[cfg(all(test, debug_assertions))]
mod tests {
    use iced::widget::space;

    use super::*;

    /// The heights of the column and of its last part, below a top 100 high
    fn heights(available: f32) -> (f32, f32) {
        let top = space().height(100.0);
        let rest = space().height(Length::Fill);
        let mut fill: Element<'_, (), iced::Theme, ()> =
            Fill::new(top, rest, available, 40.0).into();
        let mut tree = Tree::new(&fill);
        let limits = Limits::new(Size::ZERO, Size::new(300.0, f32::INFINITY));
        let node = fill.as_widget_mut().layout(&mut tree, &(), &limits);
        let rest = Layout::new(&node).child(1).bounds();
        (node.size().height, rest.height)
    }

    #[test]
    fn the_last_part_takes_what_is_left_but_never_too_little() {
        let near = |a: (f32, f32), b: (f32, f32)| {
            assert!(
                (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01,
                "{a:?}"
            );
        };
        near(heights(300.0), (300.0, 200.0));
        near(heights(120.0), (140.0, 40.0));
    }
}
