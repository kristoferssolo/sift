//! Key presses taken before the content sees them, such as to choose a hotkey
use std::slice;

use iced::{
    Element, Event, Length, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
    keyboard::{
        self, Key, Modifiers,
        key::{Named, Physical},
    },
    window,
};

type OnKey<'a, Message> = Box<dyn Fn(&Key, Physical, Modifiers) -> Option<Message> + 'a>;

/// `content` whose key presses can go to one place first
///
/// No widget inside sees a key press that was taken, and none that asks
/// whether the event was captured acts on one. The pointer keeps working.
pub struct KeyCapture<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    capture: Capture<'a, Message>,
}

enum Capture<'a, Message> {
    Nothing,
    /// Escape sends this
    Escape(Message),
    Everything {
        on_key: OnKey<'a, Message>,
        on_leave: Message,
    },
}

impl<'a, Message, Theme, Renderer> KeyCapture<'a, Message, Theme, Renderer> {
    /// `content` as it is
    #[must_use]
    pub fn new(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Self {
        Self {
            content: content.into(),
            capture: Capture::Nothing,
        }
    }

    /// Send `message` for Escape, also while a text field inside has the
    /// focus, which would keep it
    #[must_use]
    pub fn on_escape(mut self, message: Message) -> Self {
        self.capture = Capture::Escape(message);
        self
    }

    /// Give every key press to `on_key`, and send `on_leave` when the user
    /// clicks or leaves the window instead
    ///
    /// `on_key` gets the key as if no modifier was held. A key that is held
    /// down counts once.
    #[must_use]
    pub fn capturing(
        mut self,
        on_key: impl Fn(&Key, Physical, Modifiers) -> Option<Message> + 'a,
        on_leave: Message,
    ) -> Self {
        self.capture = Capture::Everything {
            on_key: Box::new(on_key),
            on_leave,
        };
        self
    }
}

impl<Message: Clone, Theme, Renderer> KeyCapture<'_, Message, Theme, Renderer> {
    /// Whether `event` must not reach the content
    fn takes(&self, event: &Event, shell: &mut Shell<'_, Message>) -> bool {
        let message = match (&self.capture, event) {
            (
                Capture::Escape(message),
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    repeat,
                    ..
                }),
            ) => (!repeat).then(|| message.clone()),
            (
                Capture::Everything { on_key, .. },
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat,
                    ..
                }),
            ) => (!repeat)
                .then(|| on_key(key, *physical_key, *modifiers))
                .flatten(),
            (
                Capture::Everything { on_leave, .. },
                Event::Mouse(mouse::Event::ButtonPressed(_))
                | Event::Window(window::Event::Unfocused),
            ) => {
                shell.publish(on_leave.clone());
                return false;
            }
            _ => return false,
        };
        if let Some(message) = message {
            shell.publish(message);
        }
        shell.capture_event();
        true
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for KeyCapture<'_, Message, Theme, Renderer>
where
    Message: Clone,
    Renderer: renderer::Renderer,
{
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(slice::from_ref(&self.content));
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
        if self.takes(event, shell) {
            return;
        }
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

impl<'a, Message, Theme, Renderer> From<KeyCapture<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(capture: KeyCapture<'a, Message, Theme, Renderer>) -> Self {
        Self::new(capture)
    }
}
