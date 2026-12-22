//! The tool and preset selectors

use std::iter;

use iced::{
    Alignment, Length,
    widget::{container, row, space},
};
use sift_core::regex::SavedPreset;
use sift_regex::Tool;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ContainerClass, SiftTheme, TextClass},
    widget::{Focusable, Label},
};

use crate::tabs::{
    parts::{Choice, icon_button, picker},
    regex::{Event, board::Board, naming::UNSAVED, view::Metrics},
};

/// Width of the preset selector, as in the mock
const PRESET_WIDTH: f32 = 170.0;
const COMPACT_PRESET_WIDTH: f32 = 116.0;

/// The band with both selectors, and a button that deletes the preset while
/// it shows unchanged
pub(super) fn header<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    board: &'a Board,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let tool = Label::new(theme, FontRole::Value, size, "Tool").class(TextClass::Dim);
    let preset = Label::new(theme, FontRole::Body, size, "Preset").class(TextClass::Dim);
    let saved = board.draft.saved_as();
    let row = row![
        tool,
        tools(theme, board),
        space::horizontal(),
        preset,
        presets(theme, metrics, board),
        saved.map(|_| delete(theme)),
    ];
    container(row.spacing(t.space.md.0).align_y(Alignment::Center))
        .padding([t.space.md.0, metrics.pad_x])
        .width(Length::Fill)
        .class(ContainerClass::Sunken)
        .into()
}

fn tools<'a>(theme: &SiftTheme, board: &Board) -> Element<'a, Event> {
    let tools: Vec<Tool> = board.tools().collect();
    let selected = board.draft.tool;
    let choice = |&value: &Tool| {
        let label = match value {
            Tool::Maps => "Maps",
            Tool::Waystones => "Waystones",
            Tool::Flasks => "Flasks",
            Tool::Custom => "Custom",
        };
        Choice {
            value,
            label: label.to_owned(),
        }
    };
    let choices = tools.iter().map(choice).collect();
    let list = picker(theme, choices, Some(&selected), Event::SelectTool);
    let [previous, next] = neighbours(&tools, &selected).map(|tool| tool.map(Event::SelectTool));
    Focusable::selector(list, previous, next).into()
}

fn presets<'a>(theme: &SiftTheme, metrics: Metrics, board: &Board) -> Element<'a, Event> {
    let preset = board.draft.saved_as();
    let selected = preset.map(|preset| preset.name.clone());
    let saved = || board.presets.iter().flatten();
    let named = |saved: &SavedPreset| Some(saved.name.clone());
    // The keys skip a preset that does not load, or they would stop at it
    let loadable = saved().filter(|saved| saved.preset.is_some());
    let loadable: Vec<_> = iter::once(None).chain(loadable.map(named)).collect();
    let choices = iter::once(None).chain(saved().map(named));
    let choices = choices.map(|name| Choice {
        label: name.as_deref().unwrap_or(UNSAVED).to_owned(),
        value: name,
    });
    let list = picker(
        theme,
        choices.collect(),
        Some(&selected),
        Event::SelectPreset,
    );
    let list = list.width(if metrics.compact {
        COMPACT_PRESET_WIDTH
    } else {
        PRESET_WIDTH
    });
    let [previous, next] =
        neighbours(&loadable, &selected).map(|name| name.map(Event::SelectPreset));
    Focusable::selector(list, previous, next).into()
}

/// The choices before and after `selected`
fn neighbours<T: Clone + PartialEq>(choices: &[T], selected: &T) -> [Option<T>; 2] {
    let at = choices.iter().position(|choice| choice == selected);
    let near = |at: Option<usize>| choices.get(at?).cloned();
    [
        near(at.and_then(|at| at.checked_sub(1))),
        near(at.and_then(|at| at.checked_add(1))),
    ]
}

fn delete<'a>(theme: &SiftTheme) -> Element<'a, Event> {
    let side = theme.tokens().control.row_height;
    let press = Some(Event::DeletePreset);
    let button = icon_button(theme, side, icons::delete(), "Delete preset", press.clone());
    Focusable::button(button, press).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_stop_at_both_ends() {
        let choices = [1, 2, 3];
        assert_eq!(neighbours(&choices, &1), [None, Some(2)]);
        assert_eq!(neighbours(&choices, &3), [Some(2), None]);
        assert_eq!(neighbours(&choices, &4), [None, None]);
    }
}
