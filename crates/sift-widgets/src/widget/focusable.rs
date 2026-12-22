//! Keyboard control of a widget that has none of its own
//!
//! iced's buttons and pick lists react to the pointer only.
use iced::{
    Background, Border, Color, Element, Event, Length, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, overlay,
        renderer::{self, Quad},
        widget::{Id, Operation, Tree, operation, tree},
    },
    keyboard::{self, Key, key::Named},
    window,
};

use crate::theme::{SiftTheme, color};

/// A control that takes keyboard focus and sends a message for its keys
///
/// The content keeps handling the pointer. A ring shows the focus only after
/// the keyboard moved it, as browsers do. The focus skips a control whose keys
/// have nothing to send.
pub struct Focusable<'a, Message, Renderer = iced::Renderer> {
    content: Element<'a, Message, SiftTheme, Renderer>,
    id: Option<Id>,
    /// The control's keys, which act once per press; a key without a message
    /// does nothing, but does not move the focus either
    keys: [(Named, Option<Message>); 2],
}

impl<'a, Message: Clone, Renderer> Focusable<'a, Message, Renderer> {
    /// A button: Space and Enter send `press`; without it, it is disabled
    pub fn button(
        content: impl Into<Element<'a, Message, SiftTheme, Renderer>>,
        press: Option<Message>,
    ) -> Self {
        let keys = [(Named::Space, press.clone()), (Named::Enter, press)];
        Self::new(content, keys)
    }

    /// A selector: the arrow keys send what selects the `previous` and the
    /// `next` option
    pub fn selector(
        content: impl Into<Element<'a, Message, SiftTheme, Renderer>>,
        previous: Option<Message>,
        next: Option<Message>,
    ) -> Self {
        let keys = [(Named::ArrowUp, previous), (Named::ArrowDown, next)];
        Self::new(content, keys)
    }

    fn new(
        content: impl Into<Element<'a, Message, SiftTheme, Renderer>>,
        keys: [(Named, Option<Message>); 2],
    ) -> Self {
        Self {
            content: content.into(),
            id: None,
            keys,
        }
    }

    #[must_use]
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    fn is_enabled(&self) -> bool {
        self.keys.iter().any(|(_, message)| message.is_some())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Focus {
    #[default]
    None,
    /// Clicked: takes keys without a ring
    Pointer,
    Keyboard,
}

#[derive(Debug, Default)]
struct State {
    focus: Focus,
    /// Whether the ring was drawn last
    shown: bool,
    /// Whether the keyboard can stop here: while enabled, and until the focus
    /// leaves a control that its own message disabled, so that Tab goes on
    /// from there
    listed: bool,
}

impl operation::Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus != Focus::None
    }

    fn focus(&mut self) {
        self.focus = Focus::Keyboard;
    }

    fn unfocus(&mut self) {
        self.focus = Focus::None;
    }
}

impl<Message, Renderer> Widget<Message, SiftTheme, Renderer> for Focusable<'_, Message, Renderer>
where
    Message: Clone,
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            listed: self.is_enabled(),
            ..State::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.listed = self.is_enabled() || state.focus != Focus::None;
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let Some(tree) = tree.children.first_mut() else {
            return Node::new(Size::ZERO);
        };
        let content = self.content.as_widget_mut().layout(tree, renderer, limits);
        Node::with_children(content.size(), vec![content])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if state.listed {
            operation.focusable(self.id.as_ref(), layout.bounds(), state);
        }
        if let Some((tree, layout)) = tree.children.first_mut().zip(layout.children().next()) {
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
        // Tab sends no message, so the view may not be rebuilt after the focus
        // left
        let state = tree.state.downcast_mut::<State>();
        state.listed = self.is_enabled() || state.focus != Focus::None;
        if let Some((tree, layout)) = tree.children.first_mut().zip(layout.children().next()) {
            self.content.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let pressed = self.is_enabled() && cursor.is_over(layout.bounds());
                state.focus = if pressed { Focus::Pointer } else { Focus::None };
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) if state.focus != Focus::None
                && !shell.is_event_captured()
                && !(modifiers.command() || modifiers.control() || modifiers.alt()) =>
            {
                let mut keys = self.keys.iter();
                if let Some((_, message)) = keys.find(|(named, _)| *key == Key::Named(*named)) {
                    if let Some(message) = message.as_ref().filter(|_| !repeat) {
                        shell.publish(message.clone());
                    }
                    shell.capture_event();
                }
            }
            _ => {}
        }
        let ring = state.focus == Focus::Keyboard;
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            state.shown = ring;
        } else if state.shown != ring {
            shell.request_redraw();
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
        let child = tree.children.first().zip(layout.children().next());
        child.map_or_else(mouse::Interaction::default, |(tree, layout)| {
            self.content
                .as_widget()
                .mouse_interaction(tree, layout, cursor, viewport, renderer)
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &SiftTheme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some((tree, layout)) = tree.children.first().zip(layout.children().next()) {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
        if tree.state.downcast_ref::<State>().focus == Focus::Keyboard {
            let t = theme.tokens();
            let width = t.focus.width.0;
            let ring = Quad {
                bounds: layout.bounds().expand(t.focus.offset.0 + width),
                border: Border {
                    color: color(t.color.focus),
                    width,
                    radius: t.radius.md.0.into(),
                },
                ..Quad::default()
            };
            renderer.fill_quad(ring, Background::Color(Color::TRANSPARENT));
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, SiftTheme, Renderer>> {
        let (tree, layout) = tree.children.first_mut().zip(layout.children().next())?;
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message, Renderer> From<Focusable<'a, Message, Renderer>>
    for Element<'a, Message, SiftTheme, Renderer>
where
    Message: Clone + 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(focusable: Focusable<'a, Message, Renderer>) -> Self {
        Self::new(focusable)
    }
}

// iced's null renderer `()` exists only in debug builds
#[cfg(all(test, debug_assertions))]
mod tests {
    use iced::{
        Point,
        advanced::clipboard,
        keyboard::{Location, Modifiers, key},
        widget::{column, space},
    };

    use super::*;
    use crate::widget::FocusWalk;

    const VIEW: Size = Size::new(40.0, 80.0);

    /// A disabled button, a selector at its last option, and a button
    fn view<'a>() -> Element<'a, &'static str, SiftTheme, ()> {
        let block = || space().width(40).height(20);
        FocusWalk::new(column![
            Focusable::button(block(), None),
            Focusable::selector(block(), Some("previous"), None),
            Focusable::button(block(), Some("press")),
        ])
        .into()
    }

    struct Window(Tree);

    impl Window {
        fn new() -> Self {
            Self(Tree::new(view().as_widget()))
        }

        fn send(&mut self, event: &Event, pointer: Point) -> Vec<&'static str> {
            let mut element = view();
            self.0.diff(&element);
            let widget = element.as_widget_mut();
            let node = widget.layout(&mut self.0, &(), &Limits::new(Size::ZERO, VIEW));
            let mut messages = Vec::new();
            widget.update(
                &mut self.0,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(pointer),
                &(),
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(VIEW),
            );
            messages
        }

        fn key(&mut self, key: Named, modifiers: Modifiers, repeat: bool) -> Vec<&'static str> {
            let event = Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(key),
                modified_key: Key::Named(key),
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: Location::Standard,
                modifiers,
                text: None,
                repeat,
            });
            self.send(&event, Point::ORIGIN)
        }

        fn press(&mut self, key: Named) -> Vec<&'static str> {
            self.key(key, Modifiers::empty(), false)
        }
    }

    #[test]
    fn each_kind_of_control_has_its_keys() {
        let mut window = Window::new();
        window.press(Named::Tab);
        assert_eq!(window.press(Named::Space), [""; 0], "a selector");
        assert_eq!(window.press(Named::ArrowUp), ["previous"]);
        window.press(Named::Tab);
        assert_eq!(window.press(Named::Space), ["press"]);
        assert_eq!(window.press(Named::Enter), ["press"]);
        assert_eq!(window.key(Named::Enter, Modifiers::ALT, false), [""; 0]);
        let held = window.key(Named::Enter, Modifiers::empty(), true);
        assert_eq!(held, [""; 0], "once per press");
    }

    #[test]
    fn a_selector_at_its_end_keeps_the_focus() {
        let mut window = Window::new();
        window.press(Named::Tab);
        assert_eq!(window.press(Named::ArrowDown), [""; 0]);
        assert_eq!(window.press(Named::ArrowUp), ["previous"]);
        window.key(Named::ArrowUp, Modifiers::empty(), true);
        assert_eq!(window.press(Named::ArrowUp), ["previous"], "still focused");
    }

    #[test]
    fn a_click_moves_the_focus_to_the_control_below_the_pointer() {
        let mut window = Window::new();
        let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        window.send(&press, Point::new(10.0, 50.0));
        assert_eq!(window.press(Named::Space), ["press"]);
        window.send(&press, Point::new(10.0, 10.0));
        assert_eq!(window.press(Named::Space), [""; 0], "a disabled button");
    }
}
