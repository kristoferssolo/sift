//! The whole window laid out and driven as iced does it, on a headless wgpu
//! renderer that shapes text with the bundled fonts

use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use iced::{
    Event, Font, Pixels, Point, Rectangle, Renderer, Size, Vector,
    advanced::{
        Layout, Shell, clipboard,
        layout::{Limits, Node},
        mouse,
        renderer::Headless,
        widget::{
            Id, Operation, Tree,
            operation::{Outcome, Scrollable, TextInput, black_box},
        },
    },
    mouse::ScrollDelta,
};
use sift_platform_api::SurfaceRect;
use sift_ui::{
    Effect, Message, OVERLAY, Ui,
    regions::{InteractiveRegions, RegionMap},
};
use sift_widgets::fonts;

use crate::common::NOW;

/// Resolves a future that is already complete, as wgpu's native adapter and
/// device requests are
fn ready<F: Future>(future: F) -> Option<F::Output> {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(future).poll(&mut context) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    }
}

/// The window on a surface, with the widget state a shell keeps
pub struct Screen {
    pub ui: Ui,
    pub size: Size,
    tree: Tree,
    renderer: Renderer,
}

impl Screen {
    /// `None` without a GPU adapter
    #[must_use]
    pub fn new(ui: Ui, size: Size) -> Option<Self> {
        fonts::load();
        let font = Font::with_name("Source Sans 3");
        let Some(renderer) = ready(<Renderer as Headless>::new(font, Pixels(16.0), None)).flatten()
        else {
            eprintln!("no GPU adapter; skipping");
            return None;
        };
        Some(Self {
            ui,
            size,
            tree: Tree::empty(),
            renderer,
        })
    }

    /// Lay the view out, send it `events` with the pointer at each point and
    /// run `operation`; returns the messages the view sent
    pub fn run(
        &mut self,
        events: &[(Event, Point)],
        operation: Option<&mut dyn Operation>,
    ) -> (Node, Vec<Message>) {
        let mut view = self.ui.view(OVERLAY);
        self.tree.diff(&view);
        let limits = Limits::new(Size::ZERO, self.size);
        let widget = view.as_widget_mut();
        let node = widget.layout(&mut self.tree, &self.renderer, &limits);
        let mut messages = Vec::new();
        for (event, pointer) in events {
            widget.update(
                &mut self.tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(*pointer),
                &self.renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(self.size),
            );
        }
        if let Some(operation) = operation {
            widget.operate(
                &mut self.tree,
                Layout::new(&node),
                &self.renderer,
                operation,
            );
        }
        (node, messages)
    }

    pub fn node(&mut self) -> Node {
        self.run(&[], None).0
    }

    /// The messages of one click at `point`
    pub fn click(&mut self, point: Point) -> Vec<Message> {
        let button = mouse::Button::Left;
        let press = Event::Mouse(mouse::Event::ButtonPressed(button));
        let release = Event::Mouse(mouse::Event::ButtonReleased(button));
        self.run(&[(press, point), (release, point)], None).1
    }

    /// Whether a selector's list is open
    pub fn has_menu(&mut self) -> bool {
        let mut view = self.ui.view(OVERLAY);
        self.tree.diff(&view);
        let limits = Limits::new(Size::ZERO, self.size);
        let widget = view.as_widget_mut();
        let node = widget.layout(&mut self.tree, &self.renderer, &limits);
        let surface = Rectangle::with_size(self.size);
        let menu = widget.overlay(
            &mut self.tree,
            Layout::new(&node),
            &self.renderer,
            &surface,
            Vector::ZERO,
        );
        menu.is_some()
    }

    pub fn scroll_down(&mut self, point: Point, pixels: f32) -> Vec<Message> {
        let delta = ScrollDelta::Pixels { x: 0.0, y: -pixels };
        let event = Event::Mouse(mouse::Event::WheelScrolled { delta });
        self.run(&[(event, point)], None).1
    }

    /// How far the part that is scrolled the furthest is scrolled
    pub fn scrolled(&mut self) -> f32 {
        let mut scrolled = Scrolled(0.0);
        self.run(&[], Some(&mut scrolled));
        scrolled.0
    }

    /// The interactive regions of the overlay
    ///
    /// # Panics
    ///
    /// Panics when the view reports none for the overlay.
    pub fn regions(&mut self) -> Vec<SurfaceRect> {
        let mut regions = InteractiveRegions::new(self.ui.scale());
        self.run(&[], Some(&mut black_box(&mut regions)));
        let Outcome::Some(mut regions) = Operation::<RegionMap>::finish(&regions) else {
            panic!("the operation always finishes with the regions");
        };
        regions.remove(&OVERLAY).unwrap()
    }

    /// Send one event and hand the window the messages it caused, as a shell
    /// does; returns their effects
    pub fn drive(&mut self, event: Event, pointer: Point) -> Vec<Effect> {
        let messages = self.run(&[(event, pointer)], None).1;
        let ui = &mut self.ui;
        messages
            .into_iter()
            .filter_map(|message| ui.update(message, NOW).effect)
            .collect()
    }

    /// Where the bounds of the mods show, in the order of the mods
    pub fn fields(&mut self) -> Vec<Rectangle> {
        let mut find = FindFields(Vec::new());
        self.run(&[], Some(&mut find));
        find.0
    }

    /// Where the listings show
    ///
    /// # Panics
    ///
    /// Panics when there are none.
    pub fn listings(&mut self) -> Rectangle {
        let mut find = FindListings(None);
        self.run(&[], Some(&mut find));
        find.0.expect("the listings show")
    }
}

struct Scrolled(f32);

impl Operation for Scrolled {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.0 = self.0.max(translation.y);
    }
}

struct FindListings(Option<Rectangle>);

impl Operation for FindListings {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new("list")) {
            self.0 = Some(bounds);
        }
    }
}

struct FindFields(Vec<Rectangle>);

impl Operation for FindFields {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text_input(&mut self, _id: Option<&Id>, bounds: Rectangle, _state: &mut dyn TextInput) {
        self.0.push(bounds);
    }
}

/// Every widget lies inside the width of the one around it
///
/// # Panics
///
/// Panics where one does not.
pub fn assert_nothing_sticks_out(layout: Layout<'_>, path: &str) {
    let outer = layout.bounds();
    for (index, child) in layout.children().enumerate() {
        let inner = child.bounds();
        let path = format!("{path}.{index}");
        assert!(
            inner.x >= outer.x - 0.5 && inner.x + inner.width <= outer.x + outer.width + 0.5,
            "{path}: {inner:?} sticks out of {outer:?}"
        );
        assert_nothing_sticks_out(child, &path);
    }
}
