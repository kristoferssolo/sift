//! A text field for a number: typed into, stepped by wheel and arrow keys
use iced::{
    Element, Event, Length, Rectangle, Size,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, renderer, text,
        widget::{Operation, Tree, tree},
    },
    keyboard::{self, Modifiers, key::Named},
    mouse::ScrollDelta,
    widget::text_input::{self, TextInput, Value, cursor},
    window,
};

/// Trackpad travel in logical pixels that counts as one step
const PIXELS_PER_STEP: f32 = 20.0;
/// Steps one wheel event makes at most
const MAX_STEPS: u8 = 10;

/// What the user does to a number besides typing it
pub struct FieldActions<'a, Message> {
    /// The field got the keyboard, so an edit may begin
    pub focus: Message,
    /// Move the number by this many steps
    pub step: Box<dyn Fn(i32) -> Message + 'a>,
    /// Empty the field: a right click
    pub clear: Message,
    /// Switch what the number belongs to: Space
    pub switch: Message,
    /// Undo the edit: Escape. Without an edit to undo, the key is left to
    /// the widgets around the field
    pub cancel: Option<Message>,
}

/// A text input that takes only the characters of a number
///
/// The first click selects the whole number, so typing replaces it. The
/// wheel steps the number under the pointer without giving the field the
/// keyboard. Enter, Tab and the arrow keys that lead out of the text are
/// left to the widgets around it.
pub struct NumberField<'a, Message, Theme, Renderer> {
    input: Element<'a, Message, Theme, Renderer>,
    value: Value,
    actions: FieldActions<'a, Message>,
}

#[derive(Debug, Default)]
struct State {
    /// Whether the focus the field has now is reported
    reported: bool,
    /// The press in progress gave the field the keyboard
    clicked_in: bool,
    /// Wheel travel that is not a whole step yet
    travel: f32,
}

impl<'a, Message, Theme, Renderer> NumberField<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: text_input::Catalog + 'a,
    Renderer: text::Renderer + 'a,
{
    /// `input`, which shows `value`
    #[must_use]
    pub fn new(
        input: TextInput<'a, Message, Theme, Renderer>,
        value: &str,
        actions: FieldActions<'a, Message>,
    ) -> Self {
        Self {
            input: input.into(),
            value: Value::new(value),
            actions,
        }
    }
}

impl<Message: Clone, Theme, Renderer: text::Renderer> NumberField<'_, Message, Theme, Renderer> {
    /// Report focus the field gained by a click or an operation
    fn report_focus(&self, tree: &mut Tree, shell: &mut Shell<'_, Message>) {
        let focused = input_state::<Renderer>(tree).is_some_and(|input| input.is_focused());
        let state = tree.state.downcast_mut::<State>();
        if focused && !state.reported {
            shell.publish(self.actions.focus.clone());
        }
        state.reported = focused;
    }

    /// What a key pressed in the focused field does
    fn key(
        &self,
        tree: &mut Tree,
        key: &keyboard::Key,
        modifiers: Modifiers,
        text: Option<&str>,
    ) -> Key<Message> {
        let keyboard::Key::Named(named) = key else {
            let shortcut = modifiers.command() || modifiers.control();
            let typed = text.unwrap_or_default().chars();
            let mut typed = typed.filter(|c| !c.is_control());
            return if shortcut || typed.all(is_numeric) {
                Key::Input
            } else {
                Key::Ignore
            };
        };
        let at = input_state::<Renderer>(tree).map(|input| input.cursor().state(&self.value));
        let leaves =
            |end| modifiers.is_empty() && at.is_none_or(|at| at == cursor::State::Index(end));
        match named {
            Named::ArrowUp => Key::Send((self.actions.step)(1)),
            Named::ArrowDown => Key::Send((self.actions.step)(-1)),
            Named::Space => Key::Send(self.actions.switch.clone()),
            Named::Escape => self.actions.cancel.clone().map_or(Key::Leave, Key::Send),
            Named::ArrowLeft if leaves(0) => Key::Leave,
            Named::ArrowRight if leaves(self.value.len()) => Key::Leave,
            Named::Enter | Named::Tab => Key::Leave,
            _ => Key::Input,
        }
    }
}

enum Key<Message> {
    Send(Message),
    /// The text input handles it
    Input,
    /// The widgets around the field handle it
    Leave,
    /// Nobody handles it
    Ignore,
}

const fn is_numeric(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | ',')
}

fn input_state<Renderer: text::Renderer>(
    tree: &mut Tree,
) -> Option<&mut text_input::State<Renderer::Paragraph>> {
    let input = tree.children.first_mut()?;
    Some(input.state.downcast_mut())
}

/// Wheel travel in steps, up being positive
fn travel(delta: ScrollDelta) -> f32 {
    match delta {
        // macOS slows the first notches of a wheel to a fraction of a line;
        // its trackpads report pixels instead
        ScrollDelta::Lines { y, .. } if cfg!(target_os = "macos") && y != 0.0 => {
            y.signum() * y.abs().max(1.0)
        }
        ScrollDelta::Lines { y, .. } => y,
        ScrollDelta::Pixels { y, .. } => y / PIXELS_PER_STEP,
    }
}

impl State {
    /// The whole steps that `travel` completes; the rest waits for more, or
    /// is dropped when the wheel turns back
    fn steps(&mut self, travel: f32) -> i32 {
        if travel * self.travel < 0.0 {
            self.travel = 0.0;
        }
        let limit = f32::from(MAX_STEPS);
        self.travel = (self.travel + travel).clamp(-limit, limit);
        let whole = (1..=MAX_STEPS)
            .rev()
            .find(|steps| self.travel.abs() >= f32::from(*steps))
            .unwrap_or(0);
        let steps = i32::from(whole);
        if self.travel < 0.0 {
            self.travel += f32::from(whole);
            steps.saturating_neg()
        } else {
            self.travel -= f32::from(whole);
            steps
        }
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for NumberField<'_, Message, Theme, Renderer>
where
    Message: Clone,
    Renderer: text::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.input)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.input));
    }

    fn size(&self) -> Size<Length> {
        self.input.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let input = self.input.as_widget_mut();
        let child = tree
            .children
            .first_mut()
            .map(|tree| input.layout(tree, renderer, limits));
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
            self.input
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
        // Focus given by an operation is reported before the key that edits
        let redraw = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        if !redraw {
            self.report_focus(tree, shell);
        }
        let over = cursor.is_over(layout.bounds());
        let reported = tree.state.downcast_ref::<State>().reported;
        match event {
            // Holding the key switches once
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(Named::Space),
                repeat: true,
                ..
            }) if reported => {
                shell.capture_event();
                return;
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) if reported => match self.key(tree, key, *modifiers, text.as_deref()) {
                Key::Input => {}
                Key::Leave => return,
                Key::Ignore => {
                    shell.capture_event();
                    return;
                }
                Key::Send(message) => {
                    shell.publish(message);
                    shell.capture_event();
                    return;
                }
            },
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if over => {
                let state = tree.state.downcast_mut::<State>();
                let steps = state.steps(travel(*delta));
                if steps != 0 {
                    shell.publish((self.actions.step)(steps));
                }
                // Not the scrollable around it either
                shell.capture_event();
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) if over => {
                shell.publish(self.actions.clear.clone());
                shell.capture_event();
                return;
            }
            _ => {}
        }
        if let Some((tree, layout)) = tree.children.first_mut().zip(layout.children().next()) {
            self.input.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                self.report_focus(tree, shell);
                let state = tree.state.downcast_mut::<State>();
                state.clicked_in = state.reported && !reported;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let state = tree.state.downcast_mut::<State>();
                if std::mem::take(&mut state.clicked_in)
                    && let Some(input) = input_state::<Renderer>(tree)
                    && input.cursor().selection(&self.value).is_none()
                {
                    input.select_all();
                    shell.request_redraw();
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
        let child = tree.children.first().zip(layout.children().next());
        child.map_or_else(mouse::Interaction::default, |(tree, layout)| {
            self.input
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
            self.input
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }
}

impl<'a, Message, Theme, Renderer> From<NumberField<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: text::Renderer + 'a,
{
    fn from(field: NumberField<'a, Message, Theme, Renderer>) -> Self {
        Self::new(field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_steps_come_out_of_partial_travel() {
        let mut state = State::default();
        assert_eq!(state.steps(0.6), 0);
        assert_eq!(state.steps(0.6), 1);
        assert_eq!(state.steps(-0.5), 0, "turning back starts over");
        assert_eq!(state.steps(-0.5), -1);
        assert_eq!(state.steps(3.0), 3);
        assert_eq!(state.steps(f32::INFINITY), 10, "never runs away");
    }

    #[test]
    fn trackpads_step_by_distance() {
        let pixels = |y| travel(ScrollDelta::Pixels { x: 0.0, y });
        assert!((pixels(PIXELS_PER_STEP) - 1.0).abs() < f32::EPSILON);
        assert!((pixels(-10.0) + 0.5).abs() < f32::EPSILON);
    }
}
