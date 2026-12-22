//! The whole window laid out and clicked as iced does it
//!
//! Text is shaped with the bundled fonts by a headless wgpu renderer, so the
//! tests skip themselves on machines without a GPU adapter.
#![cfg(test)]

pub mod common;

use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use common::{NOW, active, check, listed};
use iced::{
    Event, Font, Pixels, Point, Rectangle, Renderer, Size, Vector,
    advanced::{
        Layout, Shell, clipboard,
        layout::{Limits, Node},
        mouse,
        renderer::Headless,
        widget::{
            Id, Operation, Tree,
            operation::{Outcome, Scrollable, black_box},
        },
    },
    mouse::ScrollDelta,
};
use sift_core::price_check::{Failure, More, Prices, Results};
use sift_game::Game;
use sift_platform_api::SurfaceRect;
use sift_ui::{
    Message, OVERLAY, Ui,
    regions::{InteractiveRegions, RegionMap},
    tabs::{Message as TabMessage, Tab, price::Message as PriceMessage},
};
use sift_widgets::fonts;

const DESKTOP: Size = Size::new(1280.0, 1000.0);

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
struct Screen {
    ui: Ui,
    size: Size,
    tree: Tree,
    renderer: Renderer,
}

impl Screen {
    /// `None` without a GPU adapter
    fn new(ui: Ui, size: Size) -> Option<Self> {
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
    fn run(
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

    fn node(&mut self) -> Node {
        self.run(&[], None).0
    }

    /// The messages of one click at `point`
    fn click(&mut self, point: Point) -> Vec<Message> {
        let button = mouse::Button::Left;
        let press = Event::Mouse(mouse::Event::ButtonPressed(button));
        let release = Event::Mouse(mouse::Event::ButtonReleased(button));
        self.run(&[(press, point), (release, point)], None).1
    }

    fn scroll_down(&mut self, point: Point, pixels: f32) -> Vec<Message> {
        let delta = ScrollDelta::Pixels { x: 0.0, y: -pixels };
        let event = Event::Mouse(mouse::Event::WheelScrolled { delta });
        self.run(&[(event, point)], None).1
    }

    /// The interactive regions of the overlay
    fn regions(&mut self) -> Vec<SurfaceRect> {
        let mut regions = InteractiveRegions::default();
        self.run(&[], Some(&mut black_box(&mut regions)));
        let Outcome::Some(mut regions) = Operation::<RegionMap>::finish(&regions) else {
            panic!("the operation always finishes with the regions");
        };
        regions.remove(&OVERLAY).unwrap()
    }

    /// Where the listings show
    fn listings(&mut self) -> Rectangle {
        let mut find = FindListings(None);
        self.run(&[], Some(&mut find));
        find.0.expect("the listings show")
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
        if id == Some(&Id::new("listings")) {
            self.0 = Some(bounds);
        }
    }
}

fn window(game: Game, prices: Prices) -> Ui {
    let mut ui = Ui::new(game, NOW);
    ui.price_check(&active(check(1, game, prices)), NOW);
    ui
}

/// Every widget lies inside the width of the one around it
fn assert_nothing_sticks_out(layout: Layout<'_>, path: &str) {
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

#[test]
fn everything_fits_the_window_at_every_size() {
    let sizes = [
        DESKTOP,
        Size::new(608.0, 600.0),
        Size::new(520.0, 500.0),
        Size::new(400.0, 800.0),
    ];
    let Some(mut screen) = Screen::new(Ui::new(Game::Poe1, NOW), DESKTOP) else {
        return;
    };
    for game in [Game::Poe1, Game::Poe2] {
        screen.ui = window(game, listed());
        for size in sizes {
            screen.size = size;
            for tab in Tab::ALL {
                screen.ui.update(Message::Open(*tab), NOW);
                let node = screen.node();
                let layout = Layout::new(&node);
                let path = format!("{game:?} {tab:?} {size:?}");
                assert_nothing_sticks_out(layout, &path);
                let frame = layout.child(0).bounds();
                assert!(frame.width <= 560.0 && frame.height <= 868.0, "{path}");
                assert!(frame.y + frame.height <= size.height, "{path}");
            }
        }
    }
}

#[test]
fn the_window_keeps_its_size_whatever_it_shows() {
    let Some(mut screen) = Screen::new(window(Game::Poe1, listed()), DESKTOP) else {
        return;
    };
    let size = |screen: &mut Screen| Layout::new(&screen.node()).child(0).bounds().size();
    let full = size(&mut screen);
    assert_eq!(full, Size::new(560.0, 868.0));
    screen.ui.update(Message::Open(Tab::Settings), NOW);
    assert_eq!(size(&mut screen), full);
    screen.ui = window(Game::Poe1, Prices::Loading);
    assert_eq!(size(&mut screen), full);
}

#[test]
fn the_view_follows_a_search_through_every_outcome() {
    let empty = Prices::Listed(Results {
        total: 0,
        inexact: false,
        listings: Vec::new(),
        more: More::None,
    });
    let failed = Prices::Failed(Failure::Busy);
    let Some(mut screen) = Screen::new(Ui::new(Game::Poe1, NOW), DESKTOP) else {
        return;
    };
    screen.node();
    let outcomes = [failed, listed(), empty];
    // The widget state outlives each change, as in a running shell
    for prices in outcomes.into_iter().flat_map(|end| [Prices::Loading, end]) {
        let check = check(1, Game::Poe1, prices);
        screen.ui.price_check(&active(check), NOW);
        assert_nothing_sticks_out(Layout::new(&screen.node()), "window");
        screen.click(Point::new(300.0, 700.0));
    }
}

#[test]
fn the_whole_window_takes_clicks_wherever_it_is_and_however_it_scrolls() {
    let Some(mut screen) = Screen::new(window(Game::Poe1, listed()), Size::new(800.0, 500.0))
    else {
        return;
    };
    let at = |x, y| SurfaceRect {
        x,
        y,
        width: 560,
        height: 500,
    };
    assert_eq!(screen.regions(), [at(24, 0)]);
    screen.scroll_down(Point::new(300.0, 200.0), 120.0);
    assert_eq!(screen.regions(), [at(24, 0)], "scrolled");
    screen
        .ui
        .update(Message::Moved(Point::new(200.0, 0.0)), NOW);
    assert_eq!(screen.regions(), [at(200, 0)], "moved");
    screen.ui.update(Message::Close, NOW);
    assert_eq!(screen.regions(), [], "closed");
}

#[test]
fn a_click_on_a_row_is_one_message_from_the_part_below_the_pointer() {
    let Some(mut screen) = Screen::new(window(Game::Poe1, listed()), DESKTOP) else {
        return;
    };
    let listings = screen.listings();
    let Prices::Listed(results) = listed() else {
        panic!("listed returns listings");
    };
    let first = results.listings[0].id.clone();
    let row = listings.y + 23.0;
    let price = |message| [Message::Tab(TabMessage::Price(message))];
    let whisper = Point::new(listings.x + listings.width - 50.0, row);
    assert_eq!(
        screen.click(whisper),
        price(PriceMessage::Whisper(first.clone()))
    );
    let seller = Point::new(listings.x + 250.0, row);
    let toggle = price(PriceMessage::ToggleListing(first));
    assert_eq!(screen.click(seller), toggle);
}

#[test]
fn an_open_listing_pushes_the_next_ones_down_and_closes_again() {
    let Some(mut screen) = Screen::new(window(Game::Poe2, listed()), DESKTOP) else {
        return;
    };
    let listings = screen.listings();
    let second = Point::new(listings.x + 250.0, listings.y + 47.0 + 23.0);
    let toggled = |messages: Vec<Message>| match messages.as_slice() {
        [Message::Tab(TabMessage::Price(PriceMessage::ToggleListing(id)))] => Some(id.clone()),
        _ => None,
    };
    let below = toggled(screen.click(second)).expect("the second row");
    let first = Point::new(second.x, listings.y + 23.0);
    let opened = toggled(screen.click(first)).expect("the first row");
    assert_ne!(below, opened);
    let toggle = || {
        Message::Tab(TabMessage::Price(PriceMessage::ToggleListing(
            opened.clone(),
        )))
    };
    screen.ui.update(toggle(), NOW);
    assert_eq!(toggled(screen.click(second)), None, "the full item");
    screen.ui.update(toggle(), NOW);
    assert_eq!(toggled(screen.click(second)), Some(below));
}
