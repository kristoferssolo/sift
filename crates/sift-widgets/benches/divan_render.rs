//! Local wall-clock benchmark for laying out and drawing the sample price
//! card on the GPU
//!
//! Each iteration does what a redraw after a click costs: it toggles a mod,
//! builds the card's view, diffs it into the persistent widget tree, lays it
//! out, records its quads and text, and renders the frame with iced's
//! headless wgpu renderer, which submits the frame, waits for the GPU and
//! reads the pixels back. `empty_frame` measures the fixed render, wait and
//! readback cost with nothing drawn; subtract it from `list_card` for the
//! card's own share. The benchmark skips itself on machines without a GPU
//! adapter.

#[path = "../examples/card/mod.rs"]
pub mod card;

use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use card::{Card, CardMessage};
use divan::{Bencher, black_box};
use iced::{
    Color, Event, Font, Pixels, Point, Rectangle, Renderer, Size,
    advanced::{
        Layout, Renderer as _, Shell, clipboard,
        layout::Limits,
        mouse,
        renderer::{Headless, Style},
        widget::Tree,
    },
    time::Instant,
    window,
};
use sift_game::Game;
use sift_widgets::{
    fonts,
    theme::{SiftTheme, color},
};

fn main() {
    divan::main();
}

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
/// Logical target size: the card plus a margin
const TARGET: Size = Size::new(592.0, 560.0);

/// Resolves a future that is already complete, as wgpu's native adapter and
/// device requests are
fn ready<F: Future>(future: F) -> Option<F::Output> {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(future).poll(&mut context) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    }
}

/// A headless wgpu renderer with the bundled fonts loaded
fn renderer() -> Option<Renderer> {
    fonts::load();
    let font = Font::with_name("Source Sans 3");
    ready(<Renderer as Headless>::new(font, Pixels(16.0), None)).flatten()
}

/// The physical target size at `scale`
fn physical(scale: f32) -> Size<u32> {
    let pixels = |logical: f32| {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few thousand pixels at most, always positive"
        )]
        let pixels = (logical * scale).ceil() as u32;
        pixels
    };
    Size::new(pixels(TARGET.width), pixels(TARGET.height))
}

#[divan::bench(args = SCALES)]
fn empty_frame(bencher: Bencher<'_, '_>, scale: f32) {
    let Some(mut renderer) = renderer() else {
        eprintln!("no GPU adapter; skipping empty_frame");
        return;
    };
    let size = physical(scale);
    bencher.bench_local(|| {
        black_box(Headless::screenshot(&mut renderer, size, scale, Color::BLACK).len())
    });
}

/// The card and the widget tree that persists between its redraws
struct Scene {
    card: Card,
    tree: Tree,
    theme: SiftTheme,
}

impl Scene {
    fn new() -> Self {
        let game = Game::Poe2;
        let card = Card::new(game);
        let tree = Tree::new(card.view());
        Self {
            card,
            tree,
            theme: SiftTheme::new(game),
        }
    }

    /// Clears the previous frame, toggles a mod, then rebuilds, lays out and
    /// records the card. iced renders recorded layers without clearing them,
    /// so each frame starts with a reset, as the windowed runtime does
    fn record(&mut self, renderer: &mut Renderer) {
        let viewport = Rectangle::new(Point::ORIGIN, TARGET);
        renderer.reset(viewport);
        let style = Style {
            text_color: color(self.theme.tokens().color.text),
        };
        self.card.update(CardMessage::Include(black_box(2)));
        let mut element = self.card.view();
        self.tree.diff(&element);
        let limits = Limits::new(Size::ZERO, TARGET);
        let node = element
            .as_widget_mut()
            .layout(&mut self.tree, renderer, &limits);
        // iced widgets settle their hover and enabled status on redraw
        let redraw = Event::Window(window::Event::RedrawRequested(Instant::now()));
        let mut messages = Vec::new();
        element.as_widget_mut().update(
            &mut self.tree,
            &redraw,
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &viewport,
        );
        element.as_widget().draw(
            &self.tree,
            renderer,
            &self.theme,
            &style,
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport,
        );
    }
}

/// The CPU share: view, diff, layout and draw recording, without rendering
#[divan::bench]
fn record_card(bencher: Bencher<'_, '_>) {
    let Some(mut renderer) = renderer() else {
        eprintln!("no GPU adapter; skipping record_card");
        return;
    };
    let mut scene = Scene::new();
    bencher.bench_local(|| scene.record(&mut renderer));
}

/// The whole redraw: recording, then rendering, waiting and reading back
#[divan::bench(args = SCALES)]
fn list_card(bencher: Bencher<'_, '_>, scale: f32) {
    let Some(mut renderer) = renderer() else {
        eprintln!("no GPU adapter; skipping list_card");
        return;
    };
    let size = physical(scale);
    let mut scene = Scene::new();
    bencher.bench_local(|| {
        scene.record(&mut renderer);
        black_box(Headless::screenshot(&mut renderer, size, scale, Color::BLACK).len())
    });
}
