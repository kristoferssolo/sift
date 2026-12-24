//! A window inside a surface: dragged by its top edge and closed by Escape
use iced::{
    Element, Event, Length, Point, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    keyboard::{self, key::Named},
};

/// Content at a position the user can change by dragging
///
/// The widget fills its surface and never lets the content leave it. While a
/// drag runs, the widget tracks the pointer itself, wherever it goes, and
/// reports a new position once at the end. Escape reaches the content first.
pub struct Floating<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    position: Point,
    /// Height of the strip at the top of the content that starts a drag
    grip: f32,
    on_move: Box<dyn Fn(Point) -> Message + 'a>,
    on_escape: Message,
}

/// The drag in progress
#[derive(Debug, Default)]
struct State {
    drag: Option<Drag>,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    /// The pointer relative to the content's corner
    grabbed: Point,
    /// Where the content's corner was at first
    start: Point,
    /// The content's corner relative to the surface's
    position: Point,
}

impl<'a, Message, Theme, Renderer> Floating<'a, Message, Theme, Renderer> {
    /// `content` with its corner at `position`, dragged by its top `grip`
    /// logical pixels where no control is
    #[must_use]
    pub fn new(
        content: impl Into<Element<'a, Message, Theme, Renderer>>,
        position: Point,
        grip: f32,
        on_move: impl Fn(Point) -> Message + 'a,
        on_escape: Message,
    ) -> Self {
        Self {
            content: content.into(),
            position,
            grip,
            on_move: Box::new(on_move),
            on_escape,
        }
    }
}

/// `position` moved so that `content` stays inside `surface`
fn clamp(position: Point, content: Size, surface: Size) -> Point {
    let axis = |at: f32, content: f32, surface: f32| at.min(surface - content).max(0.0);
    Point::new(
        axis(position.x, content.width, surface.width),
        axis(position.y, content.height, surface.height),
    )
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Floating<'_, Message, Theme, Renderer>
where
    Message: Clone,
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let surface = limits.max();
        let state = tree.state.downcast_ref::<State>();
        let position = state.drag.map_or(self.position, |drag| drag.position);
        let Some(content) = tree.children.first_mut() else {
            return Node::new(surface);
        };
        let content = self
            .content
            .as_widget_mut()
            .layout(content, renderer, &limits.loose());
        let position = clamp(position, content.size(), surface);
        Node::with_children(surface, vec![content.move_to(position)])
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
            if let Some((tree, layout)) = tree.children.first_mut().zip(layout.children().next()) {
                self.content
                    .as_widget_mut()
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
        let Some((child, content)) = tree.children.first_mut().zip(layout.children().next()) else {
            return;
        };
        self.content.as_widget_mut().update(
            child, event, content, cursor, renderer, clipboard, shell, viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        let state = tree.state.downcast_mut::<State>();
        let bounds = content.bounds();
        let surface = layout.bounds();
        match event {
            // Only what the content leaves: a field with an edit to cancel
            // keeps Escape, and holding the key does not go on to close
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(Named::Escape),
                repeat: false,
                ..
            }) => {
                shell.publish(self.on_escape.clone());
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let grip = Rectangle {
                    height: self.grip,
                    ..bounds
                };
                if let Some(pointer) = cursor.position().filter(|at| grip.contains(*at)) {
                    let corner = relative(bounds.position(), surface.position());
                    state.drag = Some(Drag {
                        grabbed: relative(pointer, bounds.position()),
                        start: corner,
                        position: corner,
                    });
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(drag) = &mut state.drag {
                    let pointer = relative(*position, surface.position());
                    let corner = relative(pointer, drag.grabbed);
                    drag.position = clamp(corner, bounds.size(), surface.size());
                    shell.invalidate_layout();
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(drag) = state.drag.take() {
                    // The content may only show here because its own place
                    // is off the surface, and a click must not forget that
                    if drag.position != drag.start {
                        shell.publish((self.on_move)(drag.position));
                    }
                    shell.capture_event();
                }
            }
            _ => {}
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
        if tree.state.downcast_ref::<State>().drag.is_some() {
            return mouse::Interaction::Grabbing;
        }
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
        theme: &Theme,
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
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let (tree, layout) = tree.children.first_mut().zip(layout.children().next())?;
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

/// `point` as seen from `origin`
fn relative(point: Point, origin: Point) -> Point {
    Point::new(point.x - origin.x, point.y - origin.y)
}

impl<'a, Message, Theme, Renderer> From<Floating<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(floating: Floating<'a, Message, Theme, Renderer>) -> Self {
        Self::new(floating)
    }
}

// iced's null renderer `()` exists only in debug builds
#[cfg(all(test, debug_assertions))]
mod tests {
    use iced::{
        advanced::clipboard,
        keyboard::{Location, Modifiers, key},
        widget::{button, column, space},
    };

    use super::*;

    const SURFACE: Size = Size::new(800.0, 600.0);
    const START: Point = Point::new(24.0, 24.0);

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Message {
        Moved(Point),
        Escaped,
        Pressed,
    }

    /// A 200 by 100 window with a button at the left of its 40 high grip
    struct Window {
        position: Point,
        tree: Option<Tree>,
    }

    impl Window {
        const fn new() -> Self {
            Self {
                position: START,
                tree: None,
            }
        }

        /// Send `events`, each with the pointer at its point; returns the
        /// messages and where the content ends up
        fn send(&mut self, events: &[(Event, Point)]) -> (Vec<Message>, Point) {
            let button = button(space().width(30.0).height(40.0))
                .padding(0)
                .on_press(Message::Pressed);
            let content = column![button, space().width(200.0).height(60.0)];
            let mut element: Element<'_, Message, iced::Theme, ()> = Floating::new(
                content,
                self.position,
                40.0,
                Message::Moved,
                Message::Escaped,
            )
            .into();
            let mut tree = self.tree.take().unwrap_or_else(|| Tree::new(&element));
            tree.diff(&element);
            let limits = Limits::new(Size::ZERO, SURFACE);
            let mut node = element.as_widget_mut().layout(&mut tree, &(), &limits);
            let mut messages = Vec::new();
            for (event, pointer) in events {
                let mut shell = Shell::new(&mut messages);
                element.as_widget_mut().update(
                    &mut tree,
                    event,
                    Layout::new(&node),
                    mouse::Cursor::Available(*pointer),
                    &(),
                    &mut clipboard::Null,
                    &mut shell,
                    &Rectangle::with_size(SURFACE),
                );
                if shell.is_layout_invalid() {
                    node = element.as_widget_mut().layout(&mut tree, &(), &limits);
                }
            }
            let corner = Layout::new(&node).child(0).position();
            for message in &messages {
                if let Message::Moved(position) = message {
                    self.position = *position;
                }
            }
            self.tree = Some(tree);
            (messages, corner)
        }
    }

    const PRESS: Event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    const RELEASE: Event = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));

    const fn moved(to: Point) -> (Event, Point) {
        (Event::Mouse(mouse::Event::CursorMoved { position: to }), to)
    }

    #[test]
    fn dragging_the_grip_moves_the_window_and_reports_it_once() {
        let mut window = Window::new();
        let grip = Point::new(100.0, 30.0);
        let (messages, corner) = window.send(&[
            (PRESS, grip),
            moved(Point::new(150.0, 60.0)),
            moved(Point::new(200.0, 80.0)),
        ]);
        assert_eq!(messages, [], "the drag is still running");
        assert_eq!(corner, Point::new(124.0, 74.0));
        // The view is rebuilt in the middle of the drag
        let (messages, _) = window.send(&[(RELEASE, Point::new(200.0, 80.0))]);
        assert_eq!(messages, [Message::Moved(Point::new(124.0, 74.0))]);
        let (messages, corner) = window.send(&[moved(Point::new(400.0, 400.0))]);
        assert_eq!(messages, []);
        assert_eq!(corner, Point::new(124.0, 74.0), "the drag has ended");
    }

    #[test]
    fn a_click_on_the_grip_moves_nothing() {
        let mut window = Window::new();
        window.position = Point::new(5000.0, 24.0);
        let grip = Point::new(700.0, 30.0);
        let (messages, corner) = window.send(&[(PRESS, grip), (RELEASE, grip)]);
        assert_eq!(messages, []);
        assert_eq!(corner, Point::new(600.0, 24.0));
    }

    #[test]
    fn the_window_never_leaves_its_surface() {
        let mut window = Window::new();
        let (_, corner) = window.send(&[
            (PRESS, Point::new(100.0, 30.0)),
            moved(Point::new(5000.0, -300.0)),
        ]);
        assert_eq!(corner, Point::new(600.0, 0.0));
    }

    #[test]
    fn controls_and_the_body_start_no_drag() {
        for at in [Point::new(30.0, 30.0), Point::new(100.0, 90.0)] {
            let mut window = Window::new();
            let (_, corner) = window.send(&[(PRESS, at), moved(Point::new(300.0, 300.0))]);
            assert_eq!(corner, START, "{at:?}");
        }
        let at = Point::new(30.0, 30.0);
        let (messages, _) = Window::new().send(&[(PRESS, at), (RELEASE, at)]);
        assert_eq!(messages, [Message::Pressed]);
    }

    #[test]
    fn an_escape_the_content_leaves_is_reported() {
        let escape = |repeat| {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(Named::Escape),
                modified_key: keyboard::Key::Named(Named::Escape),
                physical_key: key::Physical::Code(key::Code::Escape),
                location: Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat,
            })
        };
        let press = |repeat| Window::new().send(&[(escape(repeat), Point::ORIGIN)]).0;
        assert_eq!(press(false), [Message::Escaped]);
        assert_eq!(press(true), [], "held since an edit was cancelled");
    }
}
