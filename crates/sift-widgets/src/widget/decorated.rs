//! A wrapper that paints a decoration behind content drawn on a new layer
//!
//! iced draws a layer's quads, then custom primitives, then images and text.
//! A textured panel's frame is a primitive, so its children go on a new layer
//! to stay above it (R9, ADR 0011).
use crate::{Element, theme::SiftTheme};
use iced::{
    Event, Length, Rectangle, Renderer, Size, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};

/// Something painted behind a wrapped element
pub trait Decoration {
    fn draw(&self, renderer: &mut Renderer, theme: &SiftTheme, bounds: Rectangle);
}

/// `content` with `decoration` painted behind it
pub struct Decorated<'a, Message, D> {
    content: Element<'a, Message>,
    decoration: D,
}

impl<'a, Message, D> Decorated<'a, Message, D> {
    pub fn new(content: impl Into<Element<'a, Message>>, decoration: D) -> Self {
        Self {
            content: content.into(),
            decoration,
        }
    }
}

impl<Message, D: Decoration> Widget<Message, SiftTheme, Renderer> for Decorated<'_, Message, D> {
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        self.decoration.draw(renderer, theme, layout.bounds());
        renderer.with_layer(*viewport, |renderer| {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, SiftTheme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a, D: Decoration + 'a> From<Decorated<'a, Message, D>> for Element<'a, Message> {
    fn from(decorated: Decorated<'a, Message, D>) -> Self {
        Self::new(decorated)
    }
}
