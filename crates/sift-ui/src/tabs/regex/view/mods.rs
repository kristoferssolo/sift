//! The mod list: a filter, then Want and Avoid for every mod

use iced::{
    Alignment, Length,
    alignment::Horizontal,
    widget::{checkbox, column, container, row, stack},
};
use sift_regex::{Engine, Entry, Mode};
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, CheckboxClass, ContainerClass, SiftTheme, TextClass},
    widget::{Label, SwitchRow, hairline},
};

use crate::tabs::{
    parts::scroll,
    regex::{
        Choice, Event,
        board::Board,
        view::{Metrics, control, field, message, per_tool, sides, text_button},
    },
};

/// The filter, the headings, and the mods that match in the height that is
/// left
pub(super) fn mods<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    board: &'a Board,
    engine: &'a Engine,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let choices = board.draft.choices(engine);
    let selected = choices
        .iter()
        .filter(|(_, choice)| choice.is_some())
        .count();
    let words: Vec<String> = board
        .draft
        .filter
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let only_selected = board.draft.only_selected;
    let mut rows = choices
        .into_iter()
        .enumerate()
        .filter(|(_, (entry, choice))| {
            (choice.is_some() || !only_selected) && matches(entry, &words)
        })
        .map(|(index, (entry, choice))| mod_row(theme, metrics, index, entry, choice))
        .peekable();
    let list = if rows.peek().is_some() {
        per_tool(board, scroll(theme, column(rows)).into())
    } else {
        let all = ("Show all mods", Event::ShowAll);
        message(theme, "No matching mods.", Some(all))
    };
    let list = container(list)
        .padding([t.space.xs.0, 0.0])
        .width(Length::Fill)
        .height(Length::Fill)
        .class(ContainerClass::Well);
    let list = container(list)
        .padding(sides(metrics).bottom(t.density.section_gap.0))
        .height(Length::Fill);
    column![
        tools(theme, metrics, board, selected),
        headings(theme, metrics, board.draft.request().mode),
        list
    ]
    .height(Length::Fill)
    .into()
}

/// Whether some line of `entry` has all of `words`
fn matches(entry: &Entry, words: &[String]) -> bool {
    entry.lines().iter().any(|line| {
        let line = line.to_lowercase();
        words.iter().all(|word| line.contains(word))
    })
}

/// The filter field, and the buttons that act on the selection
fn tools<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    board: &'a Board,
    selected: usize,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let inset = t.space.md.0;
    let left = inset.mul_add(2.0, t.icon.sm.0);
    let field = field(theme, "Filter mods", &board.draft.filter, left).on_input(Event::Filter);
    let glass = container(icons::icon(icons::search(), t.icon.sm, TextClass::Dim))
        .padding([0.0, inset])
        .center_y(Length::Fill);
    let on = board.draft.only_selected;
    let only = text_button(
        theme,
        &format!("Selected ({selected})"),
        ButtonClass::Toggle { on },
    );
    let clear = text_button(theme, "Clear", ButtonClass::Secondary);
    let any = !board.draft.is_empty();
    row![
        stack![field, glass],
        control(only, Some(Event::ToggleSelected)),
        control(clear, any.then_some(Event::Clear)),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center)
    .padding([t.space.md.0, metrics.pad_x])
    .into()
}

fn headings<'a>(theme: &SiftTheme, metrics: Metrics, mode: Mode) -> Element<'a, Event> {
    let t = theme.tokens();
    let heading = |text| Label::new(theme, FontRole::Body, t.typography.caption_size.0, text);
    let choice = |text, class| {
        heading(text)
            .class(class)
            .width(metrics.choice_width)
            .align(Horizontal::Center)
    };
    let want = match mode {
        Mode::Any => "Want any",
        Mode::All => "Want all",
    };
    let row = row![
        heading("Modifier")
            .class(TextClass::Dim)
            .width(Length::Fill),
        choice(want, TextClass::Positive),
        choice("Avoid", TextClass::Negative),
    ]
    .align_y(Alignment::Center)
    .height(t.control.height.0)
    .padding([0.0, t.space.md.0]);
    container(column![row, hairline(theme)])
        .padding(sides(metrics))
        .into()
}

/// The text of a mod in the colour of its choice, and its two checkboxes
fn mod_row<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    index: usize,
    entry: &Entry,
    chosen: Option<Choice>,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let class = match chosen {
        Some(Choice::Want) => TextClass::Positive,
        Some(Choice::Avoid) => TextClass::Negative,
        None => TextClass::Dim,
    };
    let text = column(entry.lines().iter().map(|line| {
        Label::new(
            theme,
            FontRole::Body,
            t.typography.label_size.0,
            line.as_str(),
        )
        .class(class)
        .wrapping()
        .into()
    }))
    .width(Length::Fill);
    let cell = |choice, class| {
        let toggle = Event::Toggle(index, choice);
        let pressed = toggle.clone();
        let mark = checkbox(chosen == Some(choice))
            .size(t.toggle.knob.0)
            .spacing(0)
            .class(class)
            .on_toggle(move |_| pressed.clone());
        let mark = container(mark)
            .center_x(metrics.choice_width)
            .center_y(t.control.row_height.0);
        SwitchRow::new(mark, toggle)
    };
    row![
        text,
        cell(Choice::Want, CheckboxClass::Want),
        cell(Choice::Avoid, CheckboxClass::Avoid),
    ]
    .align_y(Alignment::Center)
    .padding([0.0, t.space.md.0])
    .into()
}
