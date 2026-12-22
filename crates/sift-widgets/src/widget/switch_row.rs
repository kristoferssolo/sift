//! A row that switches something wherever it is pressed
use iced::{
    Background, Border, Color, Element, Event, Length, Rectangle, Size,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        layout::{Limits, Node},
        mouse, renderer,
        widget::{Operation, Tree, operation::Focusable, tree},
    },
    keyboard::{self, key::Named},
    touch,
};

use crate::theme::{SiftTheme, color};

/// `content` as one switch: a press anywhere on it or Space while it is
/// focused sends the message once
///
/// The focus ring shows once a key is used, not after a mere click.
pub struct SwitchRow<'a, Message, Renderer> {
    content: Element<'a, Message, SiftTheme, Renderer>,
    on_press: Message,
}

#[derive(Debug, Default)]
struct State {
    focus: Option<Focus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Clicked,
    /// Reached or used by the keyboard, so the ring shows
    Keyboard,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus.is_some()
    }

    fn focus(&mut self) {
        self.focus = Some(Focus::Keyboard);
    }

    fn unfocus(&mut self) {
        self.focus = None;
    }
}

impl<'a, Message, Renderer> SwitchRow<'a, Message, Renderer> {
    #[must_use]
    pub fn new(
        content: impl Into<Element<'a, Message, SiftTheme, Renderer>>,
        on_press: Message,
    ) -> Self {
        Self {
            content: content.into(),
            on_press,
        }
    }
}

impl<Message, Renderer> Widget<Message, SiftTheme, Renderer> for SwitchRow<'_, Message, Renderer>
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
        let state = tree.state.downcast_mut::<State>();
        operation.focusable(None, layout.bounds(), state);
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
        if let Some((tree, layout)) = tree.children.first_mut().zip(layout.children().next()) {
            self.content.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let state = tree.state.downcast_mut::<State>();
        let before = state.focus;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let over = cursor.is_over(layout.bounds());
                state.focus = over.then_some(Focus::Clicked);
                // A control in the content may have taken the press
                if over && !shell.is_event_captured() {
                    shell.publish(self.on_press.clone());
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, repeat, .. })
                if state.focus.is_some() =>
            {
                state.focus = Some(Focus::Keyboard);
                if *key == keyboard::Key::Named(Named::Space) {
                    // Holding the key switches once
                    if !repeat {
                        shell.publish(self.on_press.clone());
                    }
                    shell.capture_event();
                }
            }
            _ => {}
        }
        if state.focus != before {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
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
        if tree.state.downcast_ref::<State>().focus == Some(Focus::Keyboard) {
            let t = theme.tokens();
            let ring = renderer::Quad {
                bounds: layout.bounds().expand(t.focus.offset.0),
                border: Border {
                    color: color(t.color.focus),
                    width: t.focus.width.0,
                    radius: t.radius.sm.0.into(),
                },
                ..renderer::Quad::default()
            };
            renderer.fill_quad(ring, Background::Color(Color::TRANSPARENT));
        }
    }
}

impl<'a, Message, Renderer> From<SwitchRow<'a, Message, Renderer>>
    for Element<'a, Message, SiftTheme, Renderer>
where
    Message: Clone + 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(row: SwitchRow<'a, Message, Renderer>) -> Self {
        Self::new(row)
    }
}
