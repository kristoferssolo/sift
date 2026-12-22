//! The regex tab's widgets, laid out as in its mock

mod header;
mod mods;
mod result;

use iced::{
    Alignment, Length, Padding,
    widget::{Button, TextInput, button, column, container, responsive, sensor, space, text_input},
};
use sift_core::regex::Mods;
use sift_game::Game;
use sift_regex::{Engine, Tool};
use sift_theme::Tokens;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, SiftTheme, TextClass, TextInputClass},
    widget::{Fill, FocusWalk, Focusable, Label},
};

use crate::tabs::{
    parts::scroll,
    regex::{
        Event,
        board::Board,
        view::{header::header, mods::mods, result::result},
    },
};

/// Smallest height of the mod list and what is below it, before the whole
/// tab scrolls: three rows, and a string of five lines with its buttons
const MIN_REST: f32 = 330.0;

/// Lengths that shrink in a narrow window
#[derive(Clone, Copy, Debug)]
struct Metrics {
    compact: bool,
    /// Side padding of the tab
    pad_x: f32,
    /// Width of the Want and of the Avoid column
    choice_width: f32,
}

impl Metrics {
    fn new(t: &Tokens, width: f32) -> Self {
        let compact = width <= t.panel.compact_width.0;
        Self {
            compact,
            pad_x: if compact {
                t.space.md.0
            } else {
                t.density.pad_x.0
            },
            choice_width: t.control.row_height.0 + t.space.xxl.0,
        }
    }
}

/// The tab of one game
pub(super) fn board(board: &Board, theme: SiftTheme) -> Element<'_, Event> {
    let view = responsive(move |size| {
        let metrics = Metrics::new(theme.tokens(), size.width);
        let header = header(&theme, metrics, board);
        // Showing the tab again tries again to read the presets
        let header = if board.presets_failed {
            sensor(header).on_show(|_| Event::Load).into()
        } else {
            header
        };
        let content: Element<'_, Event> = match &board.draft.mods {
            Some(Mods::Ready(engine)) => {
                let rest = loaded(&theme, metrics, board, engine.engine());
                Fill::new(header, rest, size.height, MIN_REST).into()
            }
            Some(Mods::Failed) => column![header, failed(&theme)].into(),
            Some(Mods::Loading) => column![header, loading(&theme)].into(),
            // The core loads the mods when they first show
            None => column![
                header,
                sensor(loading(&theme))
                    .key((board.game(), board.draft.tool))
                    .on_show(|_| Event::Load)
            ]
            .into(),
        };
        scroll(&theme, content).into()
    });
    FocusWalk::new(view).into()
}

/// `content` with widget state of its own for each tool, so that another
/// tool's list starts at the top
///
/// Each tool has its own place in the column, because iced hands the state of
/// a single keyed child on to the next key.
fn per_tool<'a>(board: &Board, content: Element<'a, Event>) -> Element<'a, Event> {
    let shown = (board.game(), board.draft.tool);
    let games = [Game::Poe1, Game::Poe2].into_iter();
    let places = games.flat_map(|game| Tool::ALL.into_iter().map(move |tool| (game, tool)));
    let mut content = Some(content);
    let places = places.map(|place| {
        let content = content.take_if(|_| place == shown);
        content.unwrap_or_else(|| space().into())
    });
    column(places).into()
}

/// The mod list and the search string below the header
fn loaded<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    board: &'a Board,
    engine: &'a Engine,
) -> Element<'a, Event> {
    let list = (board.draft.tool != Tool::Custom).then(|| mods(theme, metrics, board, engine));
    column![list, result(theme, metrics, board, engine)]
        .height(Length::Fill)
        .into()
}

fn loading<'a>(theme: &SiftTheme) -> Element<'a, Event> {
    message(theme, "Loading mods…", None)
}

fn failed<'a>(theme: &SiftTheme) -> Element<'a, Event> {
    let retry = ("Try again", Event::Load);
    let text = "Couldn’t load mods. Your presets are safe.";
    message(theme, text, Some(retry))
}

/// A short line in place of content, with a button to go on
fn message<'a>(theme: &SiftTheme, text: &str, button: Option<(&str, Event)>) -> Element<'a, Event> {
    let t = theme.tokens();
    let text = Label::new(theme, FontRole::Body, t.typography.label_size.0, text);
    let button = button.map(|(label, press)| {
        control(
            text_button(theme, label, ButtonClass::Secondary),
            Some(press),
        )
    });
    let content = column![text.class(TextClass::Dim).wrapping(), button]
        .spacing(t.space.md.0)
        .align_x(Alignment::Center);
    container(content)
        .center_x(Length::Fill)
        .padding([t.space.xxl.0, t.space.md.0])
        .into()
}

/// A button as high as a row of controls
fn text_button<'a>(
    theme: &SiftTheme,
    label: &str,
    class: ButtonClass,
) -> Button<'a, Event, SiftTheme> {
    let t = theme.tokens();
    let label = Label::new(theme, FontRole::Body, t.typography.label_size.0, label);
    button(container(label).center_y(Length::Fill))
        .padding([0.0, t.control.pad_x.0])
        .height(t.control.row_height.0)
        .class(class)
}

/// A text field as high as a row of controls, with its text
/// `left` away from its left edge
fn field<'a>(
    theme: &SiftTheme,
    placeholder: &str,
    value: &str,
    left: f32,
) -> TextInput<'a, Event, SiftTheme> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let pad_y = size.mul_add(-t.typography.line_tight, t.control.row_height.0) / 2.0;
    text_input(placeholder, value)
        .font(FontRole::Body.font(t))
        .size(size)
        .line_height(t.typography.line_tight)
        .padding(Padding::from([pad_y.max(0.0), t.space.md.0]).left(left))
        .class(TextInputClass::Sunken)
}

/// `button` for the pointer and the keyboard; disabled without `press`
fn control(button: Button<'_, Event, SiftTheme>, press: Option<Event>) -> Focusable<'_, Event> {
    Focusable::button(button.on_press_maybe(press.clone()), press)
}

/// Padding only at the sides of the tab
fn sides(metrics: Metrics) -> Padding {
    Padding::from([0.0, metrics.pad_x])
}
