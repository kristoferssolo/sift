//! Keyboard focus moved between the controls of a form laid out in rows
use iced::{
    Element, Event, Length, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, overlay, renderer,
        widget::{
            Id, Operation, Tree,
            operation::{Focusable, Scrollable, TextInput, scrollable::AbsoluteOffset},
        },
    },
    keyboard::{self, Modifiers, key::Named},
};

use crate::widget::reveal_offset;

/// Room for the focus ring around a control scrolled into view
const RING_ROOM: f32 = 4.0;

/// `content` whose focusable widgets the keyboard can walk through
///
/// Tab and Shift+Tab visit every one in order and wrap around. The arrow
/// keys that a focused control leaves move to its neighbour in the row or
/// column. The control moved to is scrolled into view and its text selected.
/// Nothing gets the focus by itself.
pub struct FocusWalk<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    on_submit: Option<Message>,
}

impl<'a, Message, Theme, Renderer> FocusWalk<'a, Message, Theme, Renderer> {
    #[must_use]
    pub fn new(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Self {
        Self {
            content: content.into(),
            on_submit: None,
        }
    }

    /// Send `message` for an Enter that the focused control leaves
    #[must_use]
    pub fn on_submit(mut self, message: Message) -> Self {
        self.on_submit = Some(message);
        self
    }
}

/// Where a key moves the focus
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Next,
    Previous,
    Left,
    Right,
    Up,
    Down,
}

impl Move {
    const fn of(key: &keyboard::Key, modifiers: Modifiers) -> Option<Self> {
        let keyboard::Key::Named(named) = key else {
            return None;
        };
        match (named, modifiers) {
            (Named::Tab, Modifiers::SHIFT) => Some(Self::Previous),
            (_, modifiers) if !modifiers.is_empty() => None,
            (Named::Tab, _) => Some(Self::Next),
            (Named::ArrowLeft, _) => Some(Self::Left),
            (Named::ArrowRight, _) => Some(Self::Right),
            (Named::ArrowUp, _) => Some(Self::Up),
            (Named::ArrowDown, _) => Some(Self::Down),
            _ => None,
        }
    }
}

/// A focusable widget and the scrollable it is in
#[derive(Clone, Copy, Debug)]
struct Stop {
    bounds: Rectangle,
    scrollable: Option<Frame>,
}

impl Stop {
    fn shares_row(&self, other: &Self) -> bool {
        self.bounds.y < other.bounds.y + other.bounds.height
            && other.bounds.y < self.bounds.y + self.bounds.height
    }

    fn shares_column(&self, other: &Self) -> bool {
        (self.bounds.x - other.bounds.x).abs() < 1.0
    }
}

/// A scrollable, by its place among all of them
#[derive(Clone, Copy, Debug)]
struct Frame {
    index: usize,
    bounds: Rectangle,
    offset: f32,
}

/// Finds every focusable widget in order
#[derive(Debug, Default)]
struct Survey {
    stops: Vec<Stop>,
    focused: Option<usize>,
    scrollables: usize,
    frame: Option<Frame>,
    /// A scrollable whose content the next traversal enters
    pending: Option<Frame>,
}

impl Survey {
    /// The widget `step` leads to
    fn target(&self, step: Move) -> Option<usize> {
        let last = self.stops.len().checked_sub(1)?;
        let Some(from) = self.focused else {
            return match step {
                Move::Next => Some(0),
                Move::Previous => Some(last),
                _ => None,
            };
        };
        let origin = self.stops.get(from)?;
        let stops = || self.stops.iter().enumerate();
        let before = |fits: fn(&Stop, &Stop) -> bool| {
            stops()
                .take(from)
                .rfind(|(_, stop)| fits(stop, origin))
                .map(|(index, _)| index)
        };
        let after = |fits: fn(&Stop, &Stop) -> bool| {
            stops()
                .skip(from)
                .skip(1)
                .find(|(_, stop)| fits(stop, origin))
                .map(|(index, _)| index)
        };
        match step {
            Move::Next => after(|_, _| true).or(Some(0)),
            Move::Previous => before(|_, _| true).or(Some(last)),
            Move::Left => before(Stop::shares_row),
            Move::Right => after(Stop::shares_row),
            Move::Up => before(Stop::shares_column),
            Move::Down => after(Stop::shares_column),
        }
    }
}

impl Operation for Survey {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let outer = self.frame;
        if let Some(inner) = self.pending.take() {
            self.frame = Some(inner);
        }
        operate(self);
        self.frame = outer;
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.pending = Some(Frame {
            index: self.scrollables,
            bounds,
            offset: translation.y,
        });
        self.scrollables = self.scrollables.saturating_add(1);
    }

    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.focused = Some(self.stops.len());
        }
        self.stops.push(Stop {
            bounds,
            scrollable: self.frame,
        });
    }
}

/// Focuses one widget and scrolls it into view
struct Go {
    target: usize,
    /// The scrollable to scroll, and how far
    scroll: Option<(usize, f32)>,
    stops: usize,
    scrollables: usize,
}

impl Operation for Go {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if let Some((_, y)) = self.scroll.filter(|(index, _)| *index == self.scrollables) {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(y),
            });
        }
        self.scrollables = self.scrollables.saturating_add(1);
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.stops == self.target {
            state.focus();
        } else {
            state.unfocus();
        }
        self.stops = self.stops.saturating_add(1);
    }
}

/// Selects the text of the focusable widget at `target`
struct SelectText {
    target: usize,
    stops: usize,
}

impl Operation for SelectText {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    // A text input reports its text first and its focus second
    fn text_input(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn TextInput) {
        if self.stops == self.target {
            state.select_all();
        }
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, _state: &mut dyn Focusable) {
        self.stops = self.stops.saturating_add(1);
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for FocusWalk<'_, Message, Theme, Renderer>
where
    Message: Clone,
    Renderer: renderer::Renderer,
{
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let content = self.content.as_widget_mut();
        let child = tree
            .children
            .first_mut()
            .map(|tree| content.layout(tree, renderer, limits));
        child.map_or_else(
            || Node::new(Size::ZERO),
            |child| Node::with_children(child.size(), vec![child]),
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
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
        let Some((tree, layout)) = tree.children.first_mut().zip(layout.children().next()) else {
            return;
        };
        let content = self.content.as_widget_mut();
        content.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        }) = event
        else {
            return;
        };
        if shell.is_event_captured() {
            return;
        }
        // Holding the key submits once
        let enter = *key == keyboard::Key::Named(Named::Enter) && !repeat;
        let submit = self.on_submit.as_ref().filter(|_| enter);
        let direction = Move::of(key, *modifiers);
        if submit.is_none() && direction.is_none() {
            return;
        }
        let mut survey = Survey::default();
        content.operate(tree, layout, renderer, &mut survey);
        let target = match direction {
            Some(direction) => survey.target(direction),
            None => survey.focused,
        };
        let Some((target, stop)) = target.and_then(|at| Some((at, survey.stops.get(at)?))) else {
            return;
        };
        if let Some(message) = submit {
            shell.publish(message.clone());
        } else {
            let scroll = stop.scrollable.and_then(|frame| {
                let shown = stop.bounds.expand(RING_ROOM);
                let offset = reveal_offset(frame.bounds, frame.offset, shown)?;
                Some((frame.index, offset.max(0.0)))
            });
            let mut go = Go {
                target,
                scroll,
                stops: 0,
                scrollables: 0,
            };
            content.operate(tree, layout, renderer, &mut go);
        }
        // After Enter too: typing then starts a new number, and a selection
        // has no blinking cursor to redraw
        let mut select = SelectText { target, stops: 0 };
        content.operate(tree, layout, renderer, &mut select);
        shell.request_redraw();
        shell.capture_event();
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

impl<'a, Message, Theme, Renderer> From<FocusWalk<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(walk: FocusWalk<'a, Message, Theme, Renderer>) -> Self {
        Self::new(walk)
    }
}
