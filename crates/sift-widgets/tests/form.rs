//! A form of switches and number fields driven by mouse and keyboard
//!
//! It runs on iced's null renderer, which exists only in debug builds.
#![cfg(all(test, debug_assertions))]

use iced::{
    Element, Event, Point, Rectangle, Size,
    advanced::{
        Layout, Shell, clipboard,
        layout::Limits,
        mouse,
        widget::{
            Id, Operation, Tree,
            operation::{Focusable, Scrollable},
        },
    },
    keyboard::{self, Key, Location, Modifiers, key},
    mouse::ScrollDelta,
    widget::{column, row, scrollable, space, text_input},
};
use sift_widgets::{
    theme::SiftTheme,
    widget::{FieldActions, Floating, FocusWalk, NumberField, SwitchRow},
};

/// The number of the field in `column` of `row`
const fn id(row: usize, column: usize) -> usize {
    row.saturating_mul(10).saturating_add(column)
}

const VIEW: Size = Size::new(200.0, 60.0);

#[derive(Clone, Debug, PartialEq)]
enum Message {
    Switch(usize),
    Focus(usize),
    Typed(usize, String),
    Step(usize, i32),
    Clear(usize),
    Cancel(usize),
    Submit,
    Close,
    Moved,
}

/// Four rows 30 high of which two show: a switch 100 wide, then fields 50
/// wide numbered by [`id`]
struct Form {
    /// The field with an edit to cancel
    edited: Option<usize>,
    value: &'static str,
    tree: Tree,
}

impl Form {
    fn new(value: &'static str) -> Self {
        Self {
            edited: None,
            value,
            tree: Tree::empty(),
        }
    }

    fn view(&self) -> Element<'static, Message, SiftTheme, ()> {
        let field = |id: usize| {
            let input = text_input("min", self.value)
                .width(50)
                .padding(0)
                .size(20)
                .line_height(1.0)
                .on_input(move |text| Message::Typed(id, text));
            let actions = FieldActions {
                focus: Message::Focus(id),
                step: Box::new(move |steps| Message::Step(id, steps)),
                clear: Message::Clear(id),
                switch: Message::Switch(id / 10),
                cancel: (self.edited == Some(id)).then_some(Message::Cancel(id)),
            };
            NumberField::new(input, self.value, actions)
        };
        let rows = (0..4).map(|index| {
            let switch = SwitchRow::new(space().width(100).height(20), Message::Switch(index));
            row![switch, field(id(index, 1)), field(id(index, 2))]
                .height(30)
                .into()
        });
        let form = FocusWalk::new(scrollable(column(rows)).height(60)).on_submit(Message::Submit);
        Floating::new(form, Point::ORIGIN, 0.0, |_| Message::Moved, Message::Close).into()
    }

    /// Send `events` with the pointer at `at`
    fn send(&mut self, at: Point, events: &[Event]) -> Vec<Message> {
        let mut view = self.view();
        self.tree.diff(&view);
        let limits = Limits::new(Size::ZERO, VIEW);
        let widget = view.as_widget_mut();
        let node = widget.layout(&mut self.tree, &(), &limits);
        let mut messages = Vec::new();
        for event in events {
            widget.update(
                &mut self.tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(at),
                &(),
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(VIEW),
            );
        }
        messages
    }

    fn click(&mut self, at: Point) -> Vec<Message> {
        let button = mouse::Button::Left;
        self.send(
            at,
            &[
                Event::Mouse(mouse::Event::ButtonPressed(button)),
                Event::Mouse(mouse::Event::ButtonReleased(button)),
            ],
        )
    }

    fn press(&mut self, named: key::Named) -> Vec<Message> {
        self.press_with(named, Modifiers::empty())
    }

    fn press_with(&mut self, named: key::Named, modifiers: Modifiers) -> Vec<Message> {
        self.send(
            Point::ORIGIN,
            &[pressed(Key::Named(named), modifiers, None)],
        )
    }

    fn type_text(&mut self, text: &str) -> Vec<Message> {
        let key = Key::Character(text.into());
        self.send(
            Point::ORIGIN,
            &[pressed(key, Modifiers::empty(), Some(text))],
        )
    }

    /// The place of the focused widget in tab order and how far the form is
    /// scrolled
    fn focus(&mut self) -> (Option<usize>, f32) {
        let mut find = Find::default();
        let mut view = self.view();
        let limits = Limits::new(Size::ZERO, VIEW);
        let widget = view.as_widget_mut();
        let node = widget.layout(&mut self.tree, &(), &limits);
        widget.operate(&mut self.tree, Layout::new(&node), &(), &mut find);
        (find.focused, find.scrolled)
    }
}

fn pressed(key: Key, modifiers: Modifiers, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: text.map(Into::into),
        repeat: false,
    })
}

#[derive(Default)]
struct Find {
    stops: usize,
    focused: Option<usize>,
    scrolled: f32,
}

impl Operation for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            assert_eq!(self.focused, None, "one focus at a time");
            self.focused = Some(self.stops);
        }
        self.stops = self.stops.saturating_add(1);
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        translation: iced::Vector,
        _: &mut dyn Scrollable,
    ) {
        self.scrolled = translation.y;
    }
}

const SWITCH: Point = Point::new(50.0, 10.0);
const MIN: Point = Point::new(125.0, 10.0);
const MAX: Point = Point::new(175.0, 10.0);

#[test]
fn nothing_has_the_focus_until_the_user_asks() {
    let mut form = Form::new("35");
    assert_eq!(form.send(SWITCH, &[]), []);
    assert_eq!(form.focus(), (None, 0.0));
    for key in [
        key::Named::ArrowDown,
        key::Named::Space,
        key::Named::Enter,
        key::Named::ArrowUp,
    ] {
        assert_eq!(form.press(key), [], "{key:?}");
        assert_eq!(form.focus().0, None, "{key:?}");
    }
    form.press(key::Named::Tab);
    assert_eq!(form.focus().0, Some(0));
}

#[test]
fn tab_visits_every_control_and_wraps() {
    let mut form = Form::new("35");
    for expected in (0..12).chain([0]) {
        form.press(key::Named::Tab);
        assert_eq!(form.focus().0, Some(expected));
    }
    form.press_with(key::Named::Tab, Modifiers::SHIFT);
    assert_eq!(form.focus().0, Some(11));
    form.press_with(key::Named::Tab, Modifiers::SHIFT);
    assert_eq!(form.focus().0, Some(10));
}

#[test]
fn the_focused_control_scrolls_into_view() {
    let mut form = Form::new("35");
    form.press_with(key::Named::Tab, Modifiers::SHIFT);
    let (focused, scrolled) = form.focus();
    assert_eq!(focused, Some(11));
    assert!(scrolled > 30.0, "{scrolled}");
    form.press(key::Named::Tab);
    assert_eq!(form.focus(), (Some(0), 0.0));
}

#[test]
fn arrows_move_along_rows_and_columns() {
    let mut form = Form::new("35");
    form.press(key::Named::Tab);
    form.press(key::Named::ArrowDown);
    assert_eq!(form.focus().0, Some(3), "the next switch");
    form.press(key::Named::ArrowRight);
    assert_eq!(form.focus().0, Some(4), "its min");
    form.press(key::Named::ArrowUp);
    assert_eq!(form.focus().0, Some(4), "steps instead");
    // The text is selected, so the first key only ends the selection
    form.press(key::Named::ArrowRight);
    assert_eq!(form.focus().0, Some(4));
    form.press(key::Named::ArrowRight);
    assert_eq!(form.focus().0, Some(5), "its max");
    form.press(key::Named::ArrowRight);
    form.press(key::Named::ArrowRight);
    assert_eq!(form.focus().0, Some(5), "the row ends");
    for _ in 0..3 {
        form.press(key::Named::ArrowLeft);
    }
    assert_eq!(form.focus().0, Some(4), "through the text and out");
}

#[test]
fn an_empty_field_lets_the_arrows_out_at_once() {
    let mut form = Form::new("");
    form.press(key::Named::Tab);
    for expected in [1, 2] {
        form.press(key::Named::ArrowRight);
        assert_eq!(form.focus().0, Some(expected));
    }
    form.press(key::Named::ArrowLeft);
    assert_eq!(form.focus().0, Some(1));
}

#[test]
fn a_switch_is_pressed_anywhere_and_by_space() {
    let mut form = Form::new("35");
    for at in [Point::new(1.0, 1.0), SWITCH] {
        assert_eq!(form.click(at), [Message::Switch(0)]);
    }
    assert_eq!(form.press(key::Named::Space), [Message::Switch(0)]);
    form.press(key::Named::ArrowDown);
    assert_eq!(form.press(key::Named::Space), [Message::Switch(1)]);
    assert_eq!(form.press(key::Named::Enter), [Message::Submit]);
}

#[test]
fn the_first_click_selects_the_number_so_typing_replaces_it() {
    let mut form = Form::new("35");
    assert_eq!(form.click(MIN), [Message::Focus(1)]);
    assert_eq!(form.type_text("4"), [Message::Typed(1, "4".to_owned())]);
}

#[test]
fn a_field_reached_by_key_reports_its_focus_before_the_edit() {
    let mut form = Form::new("35");
    form.press(key::Named::Tab);
    form.press(key::Named::Tab);
    assert_eq!(
        form.type_text("-"),
        [Message::Focus(1), Message::Typed(1, "-".to_owned())]
    );
    form.press(key::Named::Tab);
    assert_eq!(
        form.press(key::Named::ArrowUp),
        [Message::Focus(2), Message::Step(2, 1)]
    );
}

#[test]
fn keys_step_switch_submit_and_only_numbers_are_typed() {
    let mut form = Form::new("35");
    form.click(MAX);
    assert_eq!(form.press(key::Named::ArrowUp), [Message::Step(2, 1)]);
    assert_eq!(form.press(key::Named::ArrowDown), [Message::Step(2, -1)]);
    assert_eq!(form.press(key::Named::Space), [Message::Switch(0)]);
    assert_eq!(form.type_text("x"), []);
    assert_eq!(form.press(key::Named::Enter), [Message::Submit]);
    assert_eq!(form.focus().0, Some(2), "Enter keeps the focus");
    assert_eq!(form.type_text("7"), [Message::Typed(2, "7".to_owned())]);
}

#[test]
fn a_held_key_switches_and_submits_once() {
    let mut form = Form::new("35");
    let held = |name| match pressed(Key::Named(name), Modifiers::empty(), None) {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
            text,
            ..
        }) => Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
            text,
            repeat: true,
        }),
        event => event,
    };
    // On the switch, then in its field
    for _ in 0..2 {
        form.press(key::Named::Tab);
        for name in [key::Named::Space, key::Named::Enter] {
            assert_ne!(form.press(name), [], "{name:?}");
            assert_eq!(form.send(Point::ORIGIN, &[held(name)]), [], "{name:?}");
        }
    }
    let up = held(key::Named::ArrowUp);
    assert_eq!(form.send(Point::ORIGIN, &[up]), [Message::Step(1, 1)]);
}

#[test]
fn the_wheel_steps_the_field_below_the_pointer_without_focus() {
    let mut form = Form::new("35");
    let wheel = |y| {
        let delta = ScrollDelta::Lines { x: 0.0, y };
        Event::Mouse(mouse::Event::WheelScrolled { delta })
    };
    assert_eq!(form.send(MIN, &[wheel(1.0)]), [Message::Step(1, 1)]);
    assert_eq!(form.send(MAX, &[wheel(-2.0)]), [Message::Step(2, -2)]);
    assert_eq!(form.focus(), (None, 0.0), "the form does not scroll");
    assert_eq!(form.send(SWITCH, &[wheel(-0.5)]), []);
    assert!(form.focus().1 > 0.0, "elsewhere it does");
}

#[test]
fn a_right_click_clears_a_field() {
    let mut form = Form::new("35");
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right));
    assert_eq!(form.send(MIN, &[press]), [Message::Clear(1)]);
}

#[test]
fn escape_cancels_an_edit_and_closes_the_window_otherwise() {
    let mut form = Form::new("35");
    form.click(MIN);
    form.edited = Some(1);
    assert_eq!(form.press(key::Named::Escape), [Message::Cancel(1)]);
    assert_eq!(form.focus().0, Some(1), "ready for another number");
    form.edited = None;
    assert_eq!(form.press(key::Named::Escape), [Message::Close]);
}

#[test]
fn a_click_elsewhere_ends_the_focus() {
    let mut form = Form::new("35");
    form.click(MIN);
    form.click(SWITCH);
    assert_eq!(form.focus().0, Some(0));
    assert_eq!(form.click(MIN), [Message::Focus(1)], "reported again");
}
