//! The tool and preset selectors

use std::{fmt, iter};

use iced::{
    Alignment, Length,
    widget::{PickList, button, container, pick_list, row, space},
};
use sift_regex::Tool;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Focusable, Label},
};

use crate::tabs::regex::{
    Event,
    board::Board,
    naming::UNSAVED,
    view::{Metrics, control},
};

/// Width of the preset selector, as in the mock
const PRESET_WIDTH: f32 = 170.0;
const COMPACT_PRESET_WIDTH: f32 = 116.0;

/// A tool as the selector names it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ToolChoice(Tool);

impl fmt::Display for ToolChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Tool::Maps => "Maps",
            Tool::Waystones => "Waystones",
            Tool::Flasks => "Flasks",
            Tool::Custom => "Custom",
        })
    }
}

/// A preset's name, or none
#[derive(Clone, Debug, PartialEq, Eq)]
struct PresetChoice(Option<String>);

impl fmt::Display for PresetChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or(UNSAVED))
    }
}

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
    let choices: Vec<ToolChoice> = board.tools().map(ToolChoice).collect();
    let selected = ToolChoice(board.draft.tool);
    let [previous, next] = neighbours(&choices, &selected);
    let select = |choice: ToolChoice| Event::SelectTool(choice.0);
    let list = pick_list(choices, Some(selected), select);
    Focusable::selector(styled(theme, list), previous.map(select), next.map(select)).into()
}

fn presets<'a>(theme: &SiftTheme, metrics: Metrics, board: &Board) -> Element<'a, Event> {
    let saved = || board.presets.iter().flatten();
    let named = |name: &String| PresetChoice(Some(name.clone()));
    let choices = |names: &mut dyn Iterator<Item = &String>| -> Vec<PresetChoice> {
        iter::once(PresetChoice(None))
            .chain(names.map(named))
            .collect()
    };
    let preset = board.draft.saved_as();
    let selected = PresetChoice(preset.map(|preset| preset.name.clone()));
    // The keys skip a preset that does not load, or they would stop at it
    let loadable = saved().filter(|preset| preset.preset.is_some());
    let loadable = choices(&mut loadable.map(|preset| &preset.name));
    let [previous, next] = neighbours(&loadable, &selected);
    let select = |choice: PresetChoice| Event::SelectPreset(choice.0);
    let all = choices(&mut saved().map(|preset| &preset.name));
    let list = pick_list(all, Some(selected), select).width(if metrics.compact {
        COMPACT_PRESET_WIDTH
    } else {
        PRESET_WIDTH
    });
    Focusable::selector(styled(theme, list), previous.map(select), next.map(select)).into()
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

/// A selector as high as a row of controls
fn styled<'a, T>(
    theme: &SiftTheme,
    list: PickList<'a, T, Vec<T>, T, Event, SiftTheme>,
) -> PickList<'a, T, Vec<T>, T, Event, SiftTheme>
where
    T: ToString + PartialEq + Clone,
{
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let pad_y = size.mul_add(-t.typography.line_tight, t.control.row_height.0) / 2.0;
    list.font(FontRole::Body.font(t))
        .text_size(size)
        .text_line_height(t.typography.line_tight)
        .padding([pad_y.max(0.0), t.space.md.0])
}

fn delete<'a>(theme: &SiftTheme) -> Element<'a, Event> {
    let t = theme.tokens();
    let side = t.control.row_height.0;
    let icon = icons::icon(icons::delete(), t.icon.md, TextClass::Dim);
    let button = button(container(icon).center(Length::Fill))
        .padding(0)
        .width(side)
        .height(side)
        .class(ButtonClass::Secondary);
    control(button, Some(Event::DeletePreset)).into()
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
