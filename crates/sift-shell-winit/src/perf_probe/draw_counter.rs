//! Passive iced widget wrapper that counts every `Widget::draw` pass without requesting frames
//!
//! Iced caches built `UserInterface` trees and redraws them on `RedrawRequested`
//! without necessarily calling the application's `view()` function again.
//! Wrapping the root element ensures widget-driven redraws are counted accurately.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use iced::{
    Element, Event, Length, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Renderer as IcedRenderer, Shell, Widget, layout, mouse, overlay,
        renderer,
        widget::{Operation, Tree, tree},
    },
};

/// Passive wrapper that delegates all widget calls while counting every `draw` invocation
pub(super) struct DrawCounter<'a, Msg, Th, R> {
    content: Element<'a, Msg, Th, R>,
    start: Instant,
    draws: Arc<AtomicU64>,
    on_draw: fn(u64, u128),
}

impl<'a, Msg, Th, R> DrawCounter<'a, Msg, Th, R> {
    pub(super) const fn new(
        content: Element<'a, Msg, Th, R>,
        start: Instant,
        draws: Arc<AtomicU64>,
        on_draw: fn(u64, u128),
    ) -> Self {
        Self {
            content,
            start,
            draws,
            on_draw,
        }
    }
}

impl<Msg, Th, R> Widget<Msg, Th, R> for DrawCounter<'_, Msg, Th, R>
where
    R: IcedRenderer,
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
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

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &R,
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
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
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
        renderer: &R,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        theme: &Th,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let seq = self.draws.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        let elapsed_us = self.start.elapsed().as_micros();
        (self.on_draw)(seq, elapsed_us);
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &R,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, Th, R>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{
        Background, Theme, Transformation,
        advanced::{clipboard, image, renderer::Quad},
        window,
    };

    struct TestRenderer;

    impl IcedRenderer for TestRenderer {
        fn start_layer(&mut self, _bounds: Rectangle) {}
        fn end_layer(&mut self) {}
        fn start_transformation(&mut self, _transformation: Transformation) {}
        fn end_transformation(&mut self) {}
        fn fill_quad(&mut self, _quad: Quad, _background: impl Into<Background>) {}
        fn reset(&mut self, _new_bounds: Rectangle) {}
        fn allocate_image(
            &mut self,
            _handle: &image::Handle,
            _callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
        ) {
        }
    }

    struct TestClipboard;

    impl Clipboard for TestClipboard {
        fn read(&self, _kind: clipboard::Kind) -> Option<String> {
            None
        }

        fn write(&mut self, _kind: clipboard::Kind, _contents: String) {}
    }

    /// Widget that requests repeated redraws without publishing any application message
    struct SelfRedrawingWidget;

    impl Widget<(), Theme, TestRenderer> for SelfRedrawingWidget {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fixed(16.0), Length::Fixed(16.0))
        }

        fn layout(
            &mut self,
            _tree: &mut Tree,
            _renderer: &TestRenderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            layout::Node::new(limits.resolve(16.0, 16.0, Size::ZERO))
        }

        fn update(
            &mut self,
            _tree: &mut Tree,
            event: &Event,
            _layout: Layout<'_>,
            _cursor: mouse::Cursor,
            _renderer: &TestRenderer,
            _clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, ()>,
            _viewport: &Rectangle,
        ) {
            if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
                shell.request_redraw();
            }
        }

        fn draw(
            &self,
            _tree: &Tree,
            _renderer: &mut TestRenderer,
            _theme: &Theme,
            _style: &renderer::Style,
            _layout: Layout<'_>,
            _cursor: mouse::Cursor,
            _viewport: &Rectangle,
        ) {
        }
    }

    fn noop_draw(_seq: u64, _elapsed_us: u128) {}

    #[test]
    fn draw_counter_observes_widget_redraws_without_application_messages() {
        let draws = Arc::new(AtomicU64::new(0));
        let mut view_calls = 0_u64;
        let mut renderer = TestRenderer;
        let mut clipboard = TestClipboard;
        let viewport = Rectangle::with_size(Size::new(64.0, 64.0));

        // Build the interface once (one view call)
        view_calls = view_calls.saturating_add(1);
        let mut root: Element<'_, (), Theme, TestRenderer> = Element::new(DrawCounter::new(
            Element::new(SelfRedrawingWidget),
            Instant::now(),
            Arc::clone(&draws),
            noop_draw,
        ));
        let mut tree = Tree::new(&root);
        let layout_node = root
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::NONE);

        // Simulate three widget-driven RedrawRequested cycles on the cached interface
        for _ in 0..3 {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            let event = Event::Window(window::Event::RedrawRequested(Instant::now()));
            root.as_widget_mut().update(
                &mut tree,
                &event,
                Layout::new(&layout_node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
            assert_eq!(
                shell.redraw_request(),
                window::RedrawRequest::NextFrame,
                "child widget requested another redraw"
            );
            assert!(
                messages.is_empty(),
                "widget redraw must not emit app messages"
            );
            root.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&layout_node),
                mouse::Cursor::Unavailable,
                &viewport,
            );
        }

        assert_eq!(view_calls, 1);
        assert_eq!(draws.load(Ordering::Relaxed), 3);
    }
}
