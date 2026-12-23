//! The regex tab's widgets, laid out as in its mock

mod header;
mod mods;
mod result;

use iced::{
    Length, Padding,
    widget::{column, responsive, sensor},
};
use sift_core::regex::Mods;
use sift_regex::{Engine, Tool};
use sift_theme::Tokens;
use sift_widgets::{
    Element,
    theme::SiftTheme,
    widget::{Fill, FocusWalk, Keyed},
};

use crate::tabs::{
    parts::{message, scroll},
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
fn per_tool<'a>(board: &Board, content: Element<'a, Event>) -> Element<'a, Event> {
    Keyed::new((board.game(), board.draft.tool), content).into()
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

/// Padding only at the sides of the tab
fn sides(metrics: Metrics) -> Padding {
    Padding::from([0.0, metrics.pad_x])
}
