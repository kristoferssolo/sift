//! Clicks and wheel steps at every control of the filter tab

use iced::{
    Event, Point,
    advanced::Layout,
    keyboard,
    mouse::{self, ScrollDelta},
};
use sift_ui::{
    Message,
    tabs::{Message as TabMessage, filter::Message as FilterMessage},
};

use crate::common::screen::Screen;

/// Both ends and the middle of every innermost widget, which finds each
/// control without knowing where it is
pub fn points(layout: Layout<'_>, points: &mut Vec<Point>) {
    let bounds = layout.bounds();
    if layout.children().next().is_none() && bounds.width > 1.0 {
        let right = bounds.x + bounds.width - 0.1;
        let xs = [bounds.x, bounds.center_x(), right];
        points.extend(xs.map(|x| Point::new(x, bounds.center_y())));
    }
    for child in layout.children() {
        self::points(child, points);
    }
}

/// The filter tab's messages among `messages`
#[must_use]
pub fn filter_messages(messages: Vec<Message>) -> Vec<FilterMessage> {
    let messages = messages.into_iter();
    messages
        .filter_map(|message| match message {
            Message::Tab(TabMessage::Filter(message)) => Some(message),
            _ => None,
        })
        .collect()
}

/// Every message that `events` at any control send, once each
pub fn sweep(screen: &mut Screen, events: &[Event]) -> Vec<FilterMessage> {
    let mut places = Vec::new();
    points(Layout::new(&screen.node()), &mut places);
    let events: Vec<_> = places
        .into_iter()
        .flat_map(|point| events.iter().map(move |event| (event.clone(), point)))
        .collect();
    let mut messages = Vec::new();
    for message in filter_messages(screen.run(&events, None).1) {
        if !messages.contains(&message) {
            messages.push(message);
        }
    }
    messages
}

/// Every message of a click at any control
pub fn clicks(screen: &mut Screen) -> Vec<FilterMessage> {
    let button = mouse::Button::Left;
    let press = Event::Mouse(mouse::Event::ButtonPressed(button));
    let release = Event::Mouse(mouse::Event::ButtonReleased(button));
    sweep(screen, &[press, release])
}

/// Every message of the wheel, which steps through closed pick lists while
/// the command key is down
pub fn wheel(screen: &mut Screen, lines: f32) -> Vec<FilterMessage> {
    let mut hold = |modifiers| {
        let event = Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers));
        screen.run(&[(event, Point::ORIGIN)], None);
    };
    hold(keyboard::Modifiers::COMMAND);
    let delta = ScrollDelta::Lines { x: 0.0, y: lines };
    let event = Event::Mouse(mouse::Event::WheelScrolled { delta });
    // A scrollable keeps the wheel to itself until the pointer leaves it
    let left = Event::Mouse(mouse::Event::CursorLeft);
    let messages = sweep(screen, &[left, event]);
    let released = keyboard::Event::ModifiersChanged(keyboard::Modifiers::empty());
    screen.run(&[(Event::Keyboard(released), Point::ORIGIN)], None);
    messages
}
