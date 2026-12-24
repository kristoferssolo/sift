//! The keyboard focus of the window

use iced::{
    Event as Input, Point, Rectangle,
    advanced::widget::{Id, Operation, operation::Focusable},
    keyboard::{self, Key, Location, Modifiers, key, key::Named},
};
use sift_ui::Message;

use crate::common::screen::Screen;

/// Where the controls that can have the keyboard focus are
#[derive(Default)]
pub struct Stops {
    pub bounds: Vec<Rectangle>,
    /// The place of the focused one in `bounds`
    pub focused: Option<usize>,
}

impl Operation for Stops {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.focused = Some(self.bounds.len());
        }
        self.bounds.push(bounds);
    }
}

#[must_use]
pub fn stops(screen: &mut Screen) -> Stops {
    let mut stops = Stops::default();
    screen.run(&[], Some(&mut stops));
    stops
}

/// Press the key `named`; returns the messages it sent
pub fn press(screen: &mut Screen, named: Named) -> Vec<Message> {
    press_with(screen, Modifiers::empty(), Key::Named(named))
}

/// Press `key` while `modifiers` are held; returns the messages it sent
pub fn press_with(screen: &mut Screen, modifiers: Modifiers, key: Key) -> Vec<Message> {
    let event = Input::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    });
    screen.run(&[(event, Point::ORIGIN)], None).1
}
