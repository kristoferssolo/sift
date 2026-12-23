//! Content whose widget state belongs to a key
use std::slice;

use iced::{
    Element, Event, Length, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
};

/// `content` with fresh widget state whenever `key` changes, so that other
/// content starts at its top
///
/// iced's keyed column cannot do this: it matches keys only when its number
/// of children changes, and hands the state of a single child on to the next
/// key.
pub struct Keyed<'a, Key, Message, Theme, Renderer> {
    key: Key,
    content: Element<'a, Message, Theme, Renderer>,
}

/// The key the widget state below belongs to
struct State<Key>(Key);

impl<'a, Key, Message, Theme, Renderer> Keyed<'a, Key, Message, Theme, Renderer> {
    #[must_use]
    pub fn new(key: Key, content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Self {
        Self {
            key,
            content: content.into(),
        }
    }
}

impl<Key, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Keyed<'_, Key, Message, Theme, Renderer>
where
    Key: Clone + PartialEq + 'static,
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<Key>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State(self.key.clone()))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let State(key) = tree.state.downcast_mut::<State<Key>>();
        if *key == self.key {
            tree.diff_children(slice::from_ref(&self.content));
        } else {
            key.clone_from(&self.key);
            tree.children = self.children();
        }
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let [tree] = tree.children.as_mut_slice() else {
            return Node::new(Size::ZERO);
        };
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for tree in &mut tree.children {
            self.content
                .as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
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
        for tree in &mut tree.children {
            self.content.as_widget_mut().update(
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
        tree.children.first().map_or_default(|tree| {
            self.content
                .as_widget()
                .mouse_interaction(tree, layout, cursor, viewport, renderer)
        })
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
        for tree in &tree.children {
            self.content
                .as_widget()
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
        let tree = tree.children.first_mut()?;
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Key, Message, Theme, Renderer> From<Keyed<'a, Key, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Key: Clone + PartialEq + 'static,
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(keyed: Keyed<'a, Key, Message, Theme, Renderer>) -> Self {
        Self::new(keyed)
    }
}
